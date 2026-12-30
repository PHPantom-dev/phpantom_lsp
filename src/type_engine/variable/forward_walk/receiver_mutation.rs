//! Receiver mutation: a call that changes the state of the object it is
//! called on invalidates what the walker knows about that object.

use super::*;

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use mago_span::HasSpan;

use crate::atom::{Atom, atom, bytes_to_str};
use crate::class_lookup::Fqn;
use crate::inheritance::AccessedMember;
use crate::php_type::{PhpType, TypeKind};
use crate::scope_collector::ScopeBody;
use crate::type_engine::call_resolution::static_writes::{
    self, BodyClasses, BodyStatics, Dispatch, FollowObjects, StaticCallee, ThisWrites,
    WrittenStatic, is_this,
};
use crate::type_engine::type_ops::condition_facts;

use super::global_state::{
    self, GlobalWrites, forget_last_errors_after_call, remembers_a_last_error,
};
use super::scope_state::{ClosureCaptureEffect, ClosureEffects, KeptMembers, MemberInvalidation};

/// Drop what a state-changing call could have altered.
///
/// A check is only worth remembering while the thing it was made about
/// still holds. `if ($stmt->fetch('id') !== false)` proves something about
/// `$stmt`'s current row; `$stmt->execute()` moves to another one, so the
/// proof describes a state the program has left.
///
/// Three things change an object behind a variable that still holds it:
/// a call on it, a call it is passed to, and a write to one of its
/// properties.  Which calls count, and how much of what is known they
/// take with them, is [`CallEffect`]'s decision, and getting it wrong the
/// other way is what made guard-then-read fail: a second getter on the
/// same object (`$r->getFileName() !== false` proved, then
/// `$r->getDocComment()` read) is not an event that unproves the first.
pub(crate) fn process_receiver_mutation<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // A write to `$x->prop` (or through it, `$x->prop['k'] = …`) is what
    // the object's own methods read, so their recorded results go stale.
    // The other properties keep what they were shown to hold.
    if let Some(object) = written_object(expr)
        && scope_reads_through(scope, &object)
    {
        apply_invalidations(
            Invalidations {
                objects: vec![Invalidation {
                    subject: object,
                    made: None,
                    members: false,
                    method: None,
                    writes: None,
                }],
                ..Invalidations::default()
            },
            scope,
            ctx,
        );
    }
}

/// Drop what one call or instantiation could have changed, once its
/// receiver and arguments have been evaluated.
///
/// The expression walk calls this at every call it evaluates, so what a
/// call changes is gone before anything evaluated after it reads it:
/// `$this->a instanceof Foo && $this->reset() && $this->a->x()` no longer
/// reads `$this->a` as a `Foo` by the time `x()` is called, when
/// `reset()` changes `$this`.
pub(crate) fn process_call_effects<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let mut invalidations = Invalidations::default();
    call_node_invalidations(expr, scope, ctx, &mut invalidations);
    match &ctx.flow.object_calls {
        // What static properties hold is not what such a walk is after,
        // and finding it out would follow the calls it is collecting.
        Some(calls) => {
            let found = object_callees(expr, scope, ctx);
            let mut calls = calls.borrow_mut();
            for callee in found {
                if !calls.contains(&callee) {
                    calls.push(callee);
                }
            }
        }
        None => forget_static_properties_after_impure_call(expr, scope, ctx),
    }
    apply_invalidations(invalidations, scope, ctx);
    if let Expression::Call(Call::Function(fc)) = expr
        && let Expression::Identifier(ident) = fc.function
    {
        global_state::shift_output_buffer_level(bytes_to_str(ident.value()), ctx.in_loop, scope);
    }
}

/// Apply what a call (or a write to a property) invalidates.
fn apply_invalidations(
    mut invalidations: Invalidations,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    extend_to_object_aliases(&mut invalidations, scope);
    global_state::forget_global_state(invalidations.global, scope);
    for name in &invalidations.error_sources {
        forget_last_errors_after_call(name, scope);
    }
    // A property a closure wrote goes back to what its declaration
    // promises, like one a call on its object may have written, along with
    // everything read through it.
    for key in &invalidations.written {
        if !scope.contains(key) && !scope_reads_through(scope, key) {
            continue;
        }
        scope.invalidate_receiver_state(
            key,
            None,
            &MemberInvalidation::Members {
                kept: KeptMembers::default(),
            },
        );
        scope.invalidate_proofs(key);
        let declared = super::cond_narrowing::declared_key_type(key, scope, ctx);
        if declared.is_empty() {
            scope.remove(key);
        } else {
            scope.set(key, declared);
        }
    }
    for invalidation in invalidations.objects {
        if !invalidation.members {
            scope.invalidate_receiver_state(
                &invalidation.subject,
                invalidation.made.as_deref(),
                &MemberInvalidation::Calls,
            );
            continue;
        }
        let writes = invalidation.writes.and_then(|writes| {
            let backend = ctx.file.backend?;
            let prefix = format!("{}->", invalidation.subject);
            let narrowed = scope
                .locals
                .compound_keys()
                .filter_map(|key| key.strip_prefix(prefix.as_str()));
            static_writes::settle_this_writes(backend, writes, narrowed)
        });
        let kept = KeptMembers {
            keys: untouched_property_keys(
                &invalidation.subject,
                invalidation.method.as_deref(),
                scope,
                ctx,
            ),
            writes,
        };
        // A property the call may have replaced no longer holds the object
        // a name copied out of it does.
        scope.unlink_object_aliases_through(&invalidation.subject, &kept);
        // A property path goes back to what its declaration promises
        // rather than out of the scope: with no entry at all, a read of
        // `$this->prop` would find the assignment the call may have
        // overwritten by scanning back through the method.  One the call
        // only appends to holds a string on top of what it held.
        let reset: Vec<(String, Vec<ResolvedType>)> = scope
            .locals
            .compound_keys()
            .filter(|key| {
                let key: &str = key;
                key != invalidation.subject
                    && !kept.keeps(&invalidation.subject, key)
                    && !condition_facts::is_call_key(key)
                    && key.ends_with(|c: char| c.is_alphanumeric() || c == '_')
                    && condition_facts::key_reads_variable(key, &invalidation.subject)
            })
            .map(|key| {
                let appended = appended_value(&invalidation.subject, key, &kept, scope);
                (key.to_string(), appended)
            })
            .collect();
        scope.invalidate_receiver_state(
            &invalidation.subject,
            invalidation.made.as_deref(),
            &MemberInvalidation::Members { kept },
        );
        for (key, appended) in reset {
            let value = if appended.is_empty() {
                super::cond_narrowing::declared_key_type(&key, scope, ctx)
            } else {
                appended
            };
            if !value.is_empty() {
                scope.set(&key, value);
            }
        }
    }
}

/// What the property path `key` holds after a call that only appends to the
/// property with `.=`: a string, beside whatever was not one.  Empty for
/// any other path.
fn appended_value(
    subject: &str,
    key: &str,
    kept: &KeptMembers,
    scope: &ScopeState,
) -> Vec<ResolvedType> {
    let Some(writes) = kept.writes.as_deref() else {
        return Vec::new();
    };
    let Some(prop) = key
        .strip_prefix(subject)
        .and_then(|rest| rest.strip_prefix("->"))
    else {
        return Vec::new();
    };
    let write = writes.get(prop);
    if !write.appended || write.assigned {
        return Vec::new();
    }
    let string = PhpType::string();
    let mut value = vec![ResolvedType::from_type_string(string.clone())];
    for rt in scope.get(key) {
        if !rt.type_string.is_subtype_of(&string) {
            ResolvedType::push_unique(&mut value, rt.clone());
        }
    }
    value
}

/// Make what a call changes on an object reach every other name that may
/// hold it: `$c = $a; $c->reset();` changes the object `$a` reads too.
fn extend_to_object_aliases(invalidations: &mut Invalidations, scope: &ScopeState) {
    if scope.object_aliases.is_none() {
        return;
    }
    for i in 0..invalidations.written.len() {
        for (alias, _) in scope.object_aliases_of(&invalidations.written[i]) {
            if !invalidations.written.contains(&alias) {
                invalidations.written.push(alias);
            }
        }
    }
    for i in 0..invalidations.objects.len() {
        let invalidation = &invalidations.objects[i];
        let (members, method) = (invalidation.members, invalidation.method.clone());
        let writes = invalidation.writes.clone();
        for (alias, _) in scope.object_aliases_of(&invalidation.subject) {
            push_unique(
                invalidations,
                Invalidation {
                    subject: alias,
                    made: None,
                    members,
                    method: method.clone(),
                    writes: writes.clone(),
                },
            );
        }
    }
}

/// Forget what the scope knows through a static property the call or
/// instantiation `expr` may have written.
///
/// A static property is no object's state, so no receiver or argument of
/// the call stands for it.  A call declared impure may have written any of
/// them; any other call writes the ones the bodies it runs assign
/// ([`static_writes`]), which is what keeps
/// `self::$instance = new self(); self::$instance->boot();` reading the
/// instance just stored.  The bodies are not read for a property nothing
/// after the call reads ([`static_reads`](super::static_reads)), nor for
/// one that holds what its declaration promises already.  A path through
/// one goes back to what its declaration promises, and a call read through
/// one is forgotten, the same as a receiver's.
fn forget_static_properties_after_impure_call(
    expr: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Checked first: the call lookups below are the expensive half, and
    // most scopes hold no static property at all.
    let mut keys: Vec<String> = scope
        .locals
        .compound_keys()
        .filter(|key| is_static_property_key(key))
        .map(|key| key.to_string())
        .collect();
    if keys.is_empty() {
        return;
    }
    if !call_is_impure(expr, scope, ctx) {
        // What the call writes, for each reach the properties ask it to be
        // followed to.
        let mut written: Vec<(FollowObjects, Vec<WrittenStatic>)> = Vec::new();
        keys.retain(|key| {
            let Some((class, name)) = static_property_of_key(key) else {
                return false;
            };
            if !super::static_reads::may_be_read_after(key, name, expr, scope, ctx)
                || holds_declared_type(key, scope, ctx)
            {
                return false;
            }
            let class = ctx.written_names().resolve_class(class);
            let objects = ctx.file.backend.map_or(FollowObjects::No, |backend| {
                static_writes::objects_to_follow(backend, &class, name)
            });
            let index = written
                .iter()
                .position(|(followed, _)| *followed == objects)
                .unwrap_or_else(|| {
                    written.push((objects, call_static_writes(expr, objects, scope, ctx)));
                    written.len() - 1
                });
            written[index]
                .1
                .iter()
                .any(|w| w.writes(&class, name, ctx.file.class_loader))
        });
    }
    for key in keys {
        let declared = if condition_facts::is_call_key(&key) {
            Vec::new()
        } else {
            super::cond_narrowing::declared_key_type(&key, scope, ctx)
        };
        if declared.is_empty() {
            scope.remove(&key);
        } else {
            scope.set(&key, declared);
        }
    }
}

/// Whether the scope says no more about `key` than its declaration does, so
/// that forgetting it would change nothing.
fn holds_declared_type(key: &str, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) -> bool {
    let known = scope.get(key);
    let declared = super::cond_narrowing::declared_key_type(key, scope, ctx);
    !known.is_empty()
        && known.len() == declared.len()
        && known.iter().zip(&declared).all(|(known, declared)| {
            known.type_string == declared.type_string
                && known.factory_count == declared.factory_count
        })
}

/// The static properties the call or instantiation `expr` may write: the
/// ones the bodies of its callee, joined over every class the receiver may
/// be, and of the closures it runs assign, themselves or through the calls
/// they make, with the ones on objects when `objects` says so.
fn call_static_writes(
    expr: &Expression<'_>,
    objects: FollowObjects,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<WrittenStatic> {
    let mut out = Vec::new();
    let backend = ctx.file.backend;
    static_writes::add_callee_static_writes(
        backend,
        &static_callees(expr, scope, ctx),
        objects,
        &mut out,
    );
    let mut add_body = |body: &BodyStatics, this: Option<Atom>| {
        let names = ctx.written_names();
        let self_class = Some(atom(&names.resolve_class("self")));
        let classes = BodyClasses {
            self_class,
            static_class: this.or(self_class),
            parent: ctx.current_class.parent_class,
        };
        let resolved = body.resolve(classes, |name, offset| {
            let info = ctx.loaders.function_loader?(name, offset)?;
            Some(static_writes::function_fqn(&info))
        });
        static_writes::add_static_writes(backend, resolved, objects, &mut out);
    };
    let Expression::Call(call) = expr else {
        return out;
    };
    let mut object_callees_of_closures = Vec::new();
    // `(function () { … })()` and `$cb()`.
    if let Call::Function(fc) = call {
        let callee = crate::parser::unwrap_parens(fc.function);
        let callee = rebound_closure_literal(callee, ctx).map_or(callee, |(literal, _)| literal);
        if let Some((body, offset)) = closure_statics(callee, scope, ctx) {
            add_body(&body, None);
            if body.calls_objects && objects != FollowObjects::No {
                let args = immediately_invoked_arg_types(&fc.argument_list, scope, ctx);
                let inferred = (!args.is_empty()).then_some(args.as_slice());
                object_callees_of_closures.extend(closure_object_callees(ctx, |ctx| {
                    with_closure_literal(callee, offset, ctx, |literal| {
                        walk_closure_literal(literal, scope, ctx, inferred, ClosureRun::Here);
                    });
                }));
            }
        }
    }
    let mut next_positional = 0usize;
    for (arg_idx, arg) in call.get_argument_list().arguments.iter().enumerate() {
        let (arg_expr, selector) = arg_expr_and_selector(arg, &mut next_positional);
        if let Some((body, offset)) = closure_statics(arg_expr, scope, ctx)
            && !body.is_empty()
            && call_may_invoke_arg_before_returning(call, &selector, scope, ctx)
        {
            let this = this_bound_elsewhere(call, arg_idx, scope, ctx)
                .and_then(|bound| bound.first()?.type_string.base_name().map(atom));
            add_body(&body, this);
            if body.calls_objects && objects != FollowObjects::No {
                object_callees_of_closures.extend(closure_object_callees(ctx, |ctx| {
                    match crate::parser::unwrap_parens(arg_expr) {
                        literal @ (Expression::Closure(_) | Expression::ArrowFunction(_)) => {
                            let argument = ClosureArgument {
                                literal,
                                index: arg_idx,
                                selector: &selector,
                            };
                            walk_closure_argument(argument, call, scope, scope, ctx);
                        }
                        _ => with_closure_literal_at(offset, ctx, |literal| {
                            walk_closure_literal(literal, scope, ctx, None, ClosureRun::Later);
                        }),
                    }
                }));
            }
        }
    }
    static_writes::add_callee_static_writes(
        backend,
        &object_callees_of_closures,
        objects,
        &mut out,
    );
    out
}

/// The methods a closure calls on objects other than `$this`, with `walk`
/// walking the closure in the context it is given.
fn closure_object_callees(
    ctx: &ForwardWalkCtx<'_>,
    walk: impl FnOnce(&ForwardWalkCtx<'_>),
) -> Vec<StaticCallee> {
    let flow = WalkFlow::collecting_object_calls();
    {
        // A transient read: the statement walk records the closure's own
        // snapshots.
        let _suspend = suspend_snapshot_recording();
        walk(&ForwardWalkCtx {
            flow: &flow,
            cursor_offset: u32::MAX,
            ..ctx.fresh()
        });
    }
    flow.into_object_calls()
}

/// Hand `read` the closure literal `callee` is, or the one at `offset` that
/// the variable it is holds.
fn with_closure_literal(
    callee: &Expression<'_>,
    offset: u32,
    ctx: &ForwardWalkCtx<'_>,
    read: impl FnOnce(&Expression<'_>),
) {
    match callee {
        Expression::Closure(_) | Expression::ArrowFunction(_) => read(callee),
        _ => with_closure_literal_at(offset, ctx, read),
    }
}

/// What running the closure `expr` is, or the variable `expr` holds, does
/// to static properties, and where the closure literal starts.
fn closure_statics<'s>(
    expr: &Expression<'_>,
    scope: &'s ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<(Cow<'s, BodyStatics>, u32)> {
    match expr {
        Expression::Variable(Variable::Direct(dv)) => scope
            .closure_statics(bytes_to_str(dv.name))
            .map(|(statics, offset)| (Cow::Borrowed(statics), offset)),
        _ => closure_literal_statics(expr, ctx)
            .map(|statics| (Cow::Owned(statics), expr.span().start.offset)),
    }
}

/// [`closure_statics`] for a closure or arrow function written in place.
fn closure_literal_statics(expr: &Expression<'_>, ctx: &ForwardWalkCtx<'_>) -> Option<BodyStatics> {
    let body = match crate::parser::unwrap_parens(expr) {
        Expression::Closure(closure) => ScopeBody::Statements(closure.body.statements.as_slice()),
        Expression::ArrowFunction(arrow) => ScopeBody::Expression(arrow.expression),
        _ => return None,
    };
    let names = ctx.written_names();
    Some(BodyStatics::of(body, &|name, _| names.resolve_class(name)))
}

/// The functions and methods the call or instantiation `expr` runs.
fn static_callees(
    expr: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<StaticCallee> {
    let on_class = |class: &Expression<'_>, name: &str| -> Vec<StaticCallee> {
        let names = ctx.written_names();
        let Some(found) = names.static_receiver_class_name(class) else {
            return Vec::new();
        };
        let found = atom(&found);
        // `parent::` and `self::` pass on what `static` is.
        let static_class = match crate::parser::unwrap_parens(class) {
            Expression::Parent(_) => atom(&names.resolve_class("self")),
            _ => found,
        };
        vec![StaticCallee::Method {
            static_class,
            class: found,
            name: atom(name),
        }]
    };
    match expr {
        Expression::Instantiation(inst) => on_class(inst.class, "__construct"),
        Expression::Call(
            Call::Method(MethodCall { object, method, .. })
            | Call::NullSafeMethod(NullSafeMethodCall { object, method, .. }),
        ) => {
            let ClassLikeMemberSelector::Identifier(ident) = method else {
                return Vec::new();
            };
            if !is_this(object) {
                return object_callees(expr, scope, ctx);
            }
            subject_class_names("$this", scope, ctx)
                .iter()
                .map(|class| StaticCallee::method_on(atom(class), bytes_to_str(ident.value)))
                .collect()
        }
        Expression::Call(Call::StaticMethod(sc)) => match &sc.method {
            ClassLikeMemberSelector::Identifier(ident) => {
                on_class(sc.class, bytes_to_str(ident.value))
            }
            _ => Vec::new(),
        },
        Expression::Call(Call::Function(fc)) => {
            let Expression::Identifier(ident) = fc.function else {
                return Vec::new();
            };
            ctx.loaders
                .function_loader
                .and_then(|loader| {
                    loader(bytes_to_str(ident.value()), fc.function.span().start.offset)
                })
                .map(|info| StaticCallee::Function(static_writes::function_fqn(&info)))
                .into_iter()
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The methods `expr` runs when it is a method call on an object other than
/// `$this`, one for each class the object may be.
fn object_callees(
    expr: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<StaticCallee> {
    let Expression::Call(
        Call::Method(MethodCall { object, method, .. })
        | Call::NullSafeMethod(NullSafeMethodCall { object, method, .. }),
    ) = expr
    else {
        return Vec::new();
    };
    let ClassLikeMemberSelector::Identifier(ident) = method else {
        return Vec::new();
    };
    if is_this(object) {
        return Vec::new();
    }
    let mut callees = Vec::new();
    let mut add = |class: Atom| {
        let callee = StaticCallee::method_on(class, bytes_to_str(ident.value));
        if !callees.contains(&callee) {
            callees.push(callee);
        }
    };
    let object = crate::parser::unwrap_parens(object);
    let chain_start = object.span().start.offset;
    let mut chains = ctx.flow.chain_receivers.borrow_mut();
    let previous = chains.remove(&chain_start);
    drop(chains);
    let is_link = matches!(
        object,
        Expression::Call(Call::Method(_) | Call::NullSafeMethod(_))
    );
    let types = resolve_rhs_with_types(
        object,
        scope,
        ctx,
        // What a chain starting here left before is of no use to its first
        // link, which a loop may reach with another receiver.
        previous.as_ref().filter(|_| is_link),
    );
    if is_link {
        let mut receiver = ExprTypes::default();
        receiver.insert(object, types.clone());
        ctx.flow
            .chain_receivers
            .borrow_mut()
            .insert(chain_start, receiver);
    }
    for rt in types {
        match &rt.class_info {
            Some(class) => add(class.fqn()),
            None => rt
                .type_string
                .union_members()
                .iter()
                .filter_map(|member| member.base_name())
                .for_each(|name| add(atom(name))),
        }
    }
    callees
}

/// The class, as written, and the name, without the `$`, of the static
/// property a scope key reads through (`Box` and `value` for
/// `Box::$value['k']`).
fn static_property_of_key(key: &str) -> Option<(&str, &str)> {
    let (class, rest) = key.split_once("::$")?;
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || !c.is_ascii()))
        .unwrap_or(rest.len());
    Some((class, &rest[..end]))
}

/// Whether a scope key reads through a static property: `self::$x`,
/// `Foo::$x->y`, `static::$x['k']`, or a call on one of those.
fn is_static_property_key(key: &str) -> bool {
    // Asked of every key a scope holds, most of which name a variable.
    if key.starts_with('$') {
        return false;
    }
    key.split_once("::").is_some_and(|(class, rest)| {
        rest.starts_with('$')
            && !class.is_empty()
            && class
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'\\' || b >= 0x80)
    })
}

/// Whether the call `expr` is declared impure.
fn call_is_impure(expr: &Expression<'_>, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) -> bool {
    let Expression::Call(call) = expr else {
        return false;
    };
    let effect = match call {
        Call::Method(MethodCall { object, method, .. })
        | Call::NullSafeMethod(NullSafeMethodCall { object, method, .. }) => {
            let ClassLikeMemberSelector::Identifier(ident) = method else {
                return false;
            };
            method_call_effect(object, bytes_to_str(ident.value), scope, ctx)
        }
        Call::StaticMethod(sc) => {
            let ClassLikeMemberSelector::Identifier(ident) = &sc.method else {
                return false;
            };
            static_call_effect(sc.class, bytes_to_str(ident.value), scope, ctx).0
        }
        Call::Function(fc) => {
            let Expression::Identifier(ident) = fc.function else {
                return false;
            };
            function_call_effect(fc.function, bytes_to_str(ident.value()), ctx)
        }
    };
    effect.forgets_own_result()
}

/// Forget what a condition proved about the result of a call declared
/// impure.
///
/// `if ($this->impure() === 1)` proves something about one evaluation;
/// the next `$this->impure()` is another one, so the result is not a
/// subject the scope can hold on to.
pub(crate) fn forget_impure_call_results(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    forget_impure_results(condition, scope, ctx, false);
}

/// [`forget_impure_call_results`] for one expression, returning whether
/// its value came from an impure call when `report` asks for that.
///
/// A call handed such a value is not the same call twice either:
/// `count(MyRecord::find())` counts what the next `find()` returns, so its
/// own result goes along with the impure call's.
fn forget_impure_results(
    expr: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    report: bool,
) -> bool {
    match expr {
        Expression::Parenthesized(inner) => {
            forget_impure_results(inner.expression, scope, ctx, report)
        }
        Expression::UnaryPrefix(unary) => forget_impure_results(unary.operand, scope, ctx, report),
        // A left-associative chain (`$a && $b && $c`) nests on the left and
        // can be thousands of operators deep, so walk the left spine in a
        // loop rather than a frame per operator.
        Expression::Binary(_) => {
            let mut spine = Vec::new();
            let mut leftmost = expr;
            while let Expression::Binary(bin) = leftmost {
                spine.push(bin.rhs);
                leftmost = bin.lhs;
            }
            forget_impure_results(leftmost, scope, ctx, false);
            for rhs in spine.into_iter().rev() {
                forget_impure_results(rhs, scope, ctx, false);
            }
            false
        }
        Expression::Call(call) => {
            let key = condition_facts::expr_to_subject_key(expr).filter(|key| scope.contains(key));
            // A type guard narrows its argument: `is_wp_error(impure())`
            // proves no more about the next `impure()` than a comparison.
            let mut impure_argument = false;
            for arg in call.get_argument_list().arguments.iter() {
                impure_argument |= forget_impure_results(arg.value(), scope, ctx, key.is_some());
            }
            if key.is_none() && !report {
                return false;
            }
            let impure = impure_argument || call_is_impure(expr, scope, ctx);
            if impure && let Some(key) = key {
                scope.remove(&key);
            }
            impure
        }
        _ => false,
    }
}

/// What the calls read so far invalidate, to be applied once they all
/// have been.
///
/// Collected rather than applied call by call so that a closure body
/// invoked on the spot can be read against the scope it runs in, which is
/// not the caller's when the callee binds the closure's `$this` (see
/// [`collect_closure_invalidations`]), while what it changes still lands
/// in the caller's.
#[derive(Default)]
struct Invalidations {
    /// The objects a call may have changed.
    objects: Vec<Invalidation>,
    /// The global state a call wrote: the filesystem, the session, the
    /// superglobals, the configuration.
    global: GlobalWrites,
    /// The functions called while the scope remembers a last-error
    /// reader's result, any of which may have recorded the next error.
    error_sources: Vec<String>,
    /// The property paths a closure body run by a call writes
    /// (`$this->items[] = …`), as scope keys.
    written: Vec<String>,
}

/// One subject a statement's calls may have changed.
struct Invalidation {
    /// Scope key of the object.
    subject: String,
    /// Key of the call doing the invalidating, whose own proof survives.
    made: Option<String>,
    /// Whether property paths through it go too, not just call results.
    members: bool,
    /// The method called on the subject, when it is the receiver.  A
    /// method its class inherits cannot write the class's private
    /// properties.
    method: Option<String>,
    /// The properties of the subject the call may change, when the bodies
    /// it runs say which.
    writes: Option<ThisWrites>,
}

/// What a call does to the objects it touches.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CallEffect {
    /// Pure, or a call that is read as changing nothing.
    None,
    /// Computes a value without being declared pure: it changes what the
    /// bodies it runs write themselves, and nothing when they write
    /// nothing, which is what keeps guard-then-read on two getters of the
    /// same object working.
    Maybe,
    /// The callee could not be found.  What it recorded about the
    /// receiver's calls goes, since keeping a stale check costs
    /// correctness, but nothing else is assumed.
    Unknown,
    /// The call changes state: it returns nothing, returns `$this`, or is
    /// declared impure.
    Changes {
        /// Declared `@impure`, so even its own result is not a stable fact.
        impure: bool,
        /// Returns `$this` without being declared impure: a fluent setter
        /// changes the receiver, not what it was handed.
        fluent: bool,
    },
    /// A built-in method that writes the objects it is handed and leaves
    /// its receiver alone (`ReflectionProperty::setRawValue()`).
    WritesArguments,
}

impl CallEffect {
    /// The effect of a call that may reach any of several callees.
    fn join(self, other: CallEffect) -> CallEffect {
        match (self, other) {
            (
                CallEffect::Changes { impure, fluent },
                CallEffect::Changes {
                    impure: other_impure,
                    fluent: other_fluent,
                },
            ) => CallEffect::Changes {
                impure: impure || other_impure,
                fluent: fluent && other_fluent,
            },
            (CallEffect::WritesArguments, CallEffect::Changes { impure, .. })
            | (CallEffect::Changes { impure, .. }, CallEffect::WritesArguments) => {
                CallEffect::Changes {
                    impure,
                    fluent: false,
                }
            }
            (CallEffect::Changes { .. }, _) => self,
            (_, CallEffect::Changes { .. }) => other,
            // One callee leaves the receiver alone and changes the
            // arguments, the other may do anything to the receiver.
            (CallEffect::WritesArguments, CallEffect::Unknown)
            | (CallEffect::Unknown, CallEffect::WritesArguments) => CallEffect::Changes {
                impure: false,
                fluent: false,
            },
            (CallEffect::WritesArguments, _) | (_, CallEffect::WritesArguments) => {
                CallEffect::WritesArguments
            }
            (CallEffect::Unknown, _) | (_, CallEffect::Unknown) => CallEffect::Unknown,
            (CallEffect::Maybe, _) | (_, CallEffect::Maybe) => CallEffect::Maybe,
            _ => CallEffect::None,
        }
    }

    /// Whether the call's own result is not worth remembering.
    fn forgets_own_result(self) -> bool {
        matches!(self, CallEffect::Changes { impure: true, .. })
    }

    /// Whether the call may change the receiver's properties without
    /// being declared to change anything, so that the bodies it runs say
    /// which.
    fn changes_members(self) -> bool {
        matches!(self, CallEffect::Changes { impure: false, .. })
    }

    /// Whether the bodies the call runs are asked what it changes: they
    /// say which properties of a call that changes members, and whether a
    /// call that computes a value changes any.
    fn asks_bodies(self) -> bool {
        self.changes_members() || self == CallEffect::Maybe
    }

    /// The effect on the receiver, and the properties of it that go, once
    /// the bodies have said what they write.  A call that computes a value
    /// changes the receiver only when they write some property of it.  When
    /// they only write to the objects its properties hold, just what they
    /// write there goes.
    fn on_receiver(self, writes: Option<ThisWrites>) -> (CallEffect, Option<ThisWrites>) {
        if self != CallEffect::Maybe {
            return (self, writes);
        }
        let changed = writes.and_then(|writes| {
            if writes.bodies_write() {
                Some(writes)
            } else {
                writes.only_through().map(Rc::new)
            }
        });
        match changed {
            Some(writes) => (
                CallEffect::Changes {
                    impure: false,
                    fluent: false,
                },
                Some(writes),
            ),
            None => (CallEffect::None, None),
        }
    }

    /// Whether the objects passed to the call may have changed.
    fn changes_arguments(self) -> bool {
        matches!(
            self,
            CallEffect::Changes { fluent: false, .. } | CallEffect::WritesArguments
        )
    }
}

/// Walk `expr` for calls, collecting what each one invalidates.
///
/// For a closure body read as though it ran at its call site (see
/// [`collect_closure_invalidations`]); the expression walk visits the calls
/// it evaluates one at a time, through [`process_call_effects`].
fn collect_call_invalidations<'b>(
    expr: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    out: &mut Invalidations,
) {
    match expr {
        Expression::Parenthesized(inner) => {
            collect_call_invalidations(inner.expression, scope, ctx, out)
        }
        Expression::Assignment(assignment) => {
            push_written_property(assignment.lhs, out);
            collect_call_invalidations(assignment.rhs, scope, ctx, out)
        }
        Expression::UnaryPostfix(unary) => push_written_property(unary.operand, out),
        Expression::Binary(bin) => {
            collect_call_invalidations(bin.lhs, scope, ctx, out);
            collect_call_invalidations(bin.rhs, scope, ctx, out);
        }
        Expression::UnaryPrefix(unary) => {
            if unary.operator.is_increment_or_decrement() {
                push_written_property(unary.operand, out);
            }
            collect_call_invalidations(unary.operand, scope, ctx, out)
        }
        Expression::Instantiation(inst) => {
            if let Some(args) = inst.argument_list.as_ref() {
                for arg in args.arguments.iter() {
                    collect_call_invalidations(arg.value(), scope, ctx, out);
                }
            }
            call_node_invalidations(expr, scope, ctx, out);
        }
        Expression::Call(call) => {
            // A chained call's receiver is itself a call, and an argument
            // may hold one too, so both are searched.  A closure or a
            // variable holding one is the call's own business, below.
            let (object, args) = match call {
                Call::Method(mc) => (Some(mc.object), &mc.argument_list),
                Call::NullSafeMethod(mc) => (Some(mc.object), &mc.argument_list),
                Call::Function(fc) => (None, &fc.argument_list),
                Call::StaticMethod(sc) => (None, &sc.argument_list),
            };
            if let Some(object) = object {
                collect_call_invalidations(object, scope, ctx, out);
            }
            for arg in args.arguments.iter() {
                if !matches!(
                    arg.value(),
                    Expression::Closure(_)
                        | Expression::ArrowFunction(_)
                        | Expression::Variable(Variable::Direct(_))
                ) {
                    collect_call_invalidations(arg.value(), scope, ctx, out);
                }
            }
            call_node_invalidations(expr, scope, ctx, out);
        }
        _ => {}
    }
}

/// What one call or instantiation invalidates, apart from the calls nested
/// in its receiver and its arguments.
fn call_node_invalidations<'b>(
    expr: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    out: &mut Invalidations,
) {
    out.global.merge(call_global_writes(expr, scope, ctx));
    match expr {
        Expression::Instantiation(inst) => {
            let Some(args) = inst.argument_list.as_ref() else {
                return;
            };
            if !any_argument_has_state(args, scope) {
                return;
            }
            // A constructor that returns nothing is still not read as
            // changing its arguments: building an object from them is what
            // it is for.  Only a declared `@impure` says otherwise.
            let impure = static_receiver_class(inst.class, ctx)
                .is_some_and(|cls| declared_purity(&cls, "__construct", ctx) == Some(false));
            if impure {
                push_argument_invalidations(args, scope, out);
            }
        }
        Expression::Call(call) => {
            let args = match call {
                Call::Method(mc) => &mc.argument_list,
                Call::NullSafeMethod(mc) => &mc.argument_list,
                Call::Function(fc) => &fc.argument_list,
                Call::StaticMethod(sc) => &sc.argument_list,
            };

            // `(function () { … })()` runs its body right here, so a
            // state-changing call inside it reaches the same `$this` and
            // captured variables the outer scope already tracks under
            // those names, exactly as if the body were inlined at the
            // call site. `$cb()` is the same thing one step removed: `$cb`
            // is provably invoked (calling a variable always runs
            // whatever it holds), so whatever the closure literal last
            // assigned to it was proven to do applies here too.
            if let Call::Function(fc) = call {
                match crate::parser::unwrap_parens(fc.function) {
                    Expression::Closure(closure) => {
                        collect_closure_invalidations(closure, scope, true, ctx, out);
                    }
                    Expression::ArrowFunction(arrow) => {
                        collect_arrow_function_invalidations(arrow, scope, true, ctx, out);
                    }
                    Expression::Variable(Variable::Direct(dv))
                        if scope.holds_closure_literal(bytes_to_str(dv.name)) =>
                    {
                        apply_stored_closure_effects(scope, bytes_to_str(dv.name), true, out);
                    }
                    // A name, or a string naming a function, is looked up
                    // below like any function call.
                    Expression::Identifier(_) | Expression::Literal(_) => {}
                    // A closure the walk has not seen written (a parameter,
                    // a property, another call's result) may have captured
                    // the object `$this` is and write any property of it,
                    // the way a method that returns nothing may.
                    callee => {
                        if let Some((literal, this_is_callers)) =
                            rebound_closure_literal(callee, ctx)
                        {
                            match literal {
                                Expression::Closure(closure) => collect_closure_invalidations(
                                    closure,
                                    scope,
                                    this_is_callers,
                                    ctx,
                                    out,
                                ),
                                Expression::ArrowFunction(arrow) => {
                                    collect_arrow_function_invalidations(
                                        arrow,
                                        scope,
                                        this_is_callers,
                                        ctx,
                                        out,
                                    )
                                }
                                _ => {}
                            }
                        } else if scope_reads_through(scope, "$this") {
                            push_unique(
                                out,
                                Invalidation {
                                    subject: "$this".to_string(),
                                    made: None,
                                    members: true,
                                    method: None,
                                    writes: None,
                                },
                            );
                        }
                    }
                }
            }

            // What a callable argument does matters only to a scope holding
            // something a call could change, and finding out means asking
            // the callee, which resolves its receiver.
            let arguments = if scope_holds_call_state(scope) {
                args.arguments.as_slice()
            } else {
                &[]
            };
            let mut next_positional = 0usize;
            for (arg_idx, arg) in arguments.iter().enumerate() {
                let (arg_expr, selector) = arg_expr_and_selector(arg, &mut next_positional);
                // A callable argument the callee may invoke before returning
                // (`call_user_func($cb)`, `array_map($cb, …)`, a method
                // whose parameter says nothing) runs the same way; one it
                // declares it keeps for later
                // (`@param-later-invoked-callable`) is left alone here.
                // The closure itself may be written inline, or named by a
                // variable it was assigned to earlier (`$cb = function ()
                // {…}; call_user_func($cb);`) — either way, what it does
                // to its captures was already worked out where it was
                // assigned or is worked out here.
                // Asking the callee is the expensive half, so it is only
                // asked about an argument that has captures for the answer
                // to apply.
                match arg_expr {
                    Expression::Closure(closure) => {
                        if call_may_invoke_arg_before_returning(call, &selector, scope, ctx) {
                            collect_argument_closure_invalidations(
                                call, arg_idx, closure, scope, ctx, out,
                            );
                        }
                    }
                    Expression::ArrowFunction(arrow) => {
                        if call_may_invoke_arg_before_returning(call, &selector, scope, ctx) {
                            // An arrow function bound elsewhere (rare) runs on
                            // another `$this`.
                            let this_is_callers = arrow.r#static.is_none()
                                && this_bound_elsewhere(call, arg_idx, scope, ctx).is_none();
                            collect_arrow_function_invalidations(
                                arrow,
                                scope,
                                this_is_callers,
                                ctx,
                                out,
                            );
                        }
                    }
                    Expression::Variable(Variable::Direct(dv)) => {
                        let name = bytes_to_str(dv.name);
                        if !scope.closure_capture_effects(name).is_empty()
                            && call_may_invoke_arg_before_returning(call, &selector, scope, ctx)
                        {
                            // The callee binds the closure the variable holds
                            // as it would one written here, whatever `$this`
                            // it had where it was written.
                            let rebound = this_bound_elsewhere(call, arg_idx, scope, ctx).is_some();
                            apply_stored_closure_effects(scope, name, !rebound, out);
                        }
                    }
                    _ => {}
                }
            }

            match call {
                Call::Method(MethodCall { object, method, .. })
                | Call::NullSafeMethod(NullSafeMethodCall { object, method, .. }) => {
                    // A name in braces or a variable may reach any method,
                    // so the call is read as one that changes the receiver,
                    // as PHPStan reads it, whatever the name turns out to be.
                    let method_name = match method {
                        ClassLikeMemberSelector::Identifier(ident) => {
                            Some(bytes_to_str(ident.value))
                        }
                        ClassLikeMemberSelector::Missing(_) => return,
                        _ => None,
                    };
                    // Rendering the receiver's key costs the length of its
                    // chain, which a fluent chain pays at every link, so it
                    // is skipped when nothing could read through it.
                    let receiver = scope_tracks_paths(scope)
                        .then(|| condition_facts::expr_to_subject_key(object))
                        .flatten();
                    let receiver_has_state = receiver
                        .as_deref()
                        .is_some_and(|r| scope_reads_through(scope, r));
                    // Checked before the class lookup below, which is the
                    // expensive half: the great majority of calls reach
                    // this and stop.
                    if !receiver_has_state && !any_argument_has_state(args, scope) {
                        return;
                    }
                    let effect = match method_name {
                        Some(name) => method_call_effect(object, name, scope, ctx),
                        None => CallEffect::Changes {
                            impure: false,
                            fluent: false,
                        },
                    };
                    if let Some(receiver) = receiver.filter(|_| receiver_has_state) {
                        let writes = method_name
                            .filter(|_| {
                                effect.asks_bodies() && scope_holds_property_of(scope, &receiver)
                            })
                            .and_then(|name| {
                                let callees = subject_class_names(&receiver, scope, ctx)
                                    .iter()
                                    .map(|class| StaticCallee::method_on(atom(class), name))
                                    .collect::<Vec<_>>();
                                callees_this_writes(&callees, Dispatch::Dynamic, ctx)
                            });
                        let (effect, writes) = effect.on_receiver(writes);
                        push_receiver_invalidation(
                            receiver,
                            method_name,
                            expr,
                            effect,
                            writes,
                            out,
                        );
                    }
                    if effect.changes_arguments() {
                        push_argument_invalidations(args, scope, out);
                    }
                }
                Call::StaticMethod(sc) => {
                    let ident = match &sc.method {
                        ClassLikeMemberSelector::Identifier(ident) => ident,
                        ClassLikeMemberSelector::Missing(_) => return,
                        // A name in braces or a variable may reach any
                        // method, so what it is handed may change, the way a
                        // dynamic instance call is read.
                        _ => {
                            if any_argument_has_state(args, scope) {
                                push_argument_invalidations(args, scope, out);
                            }
                            return;
                        }
                    };
                    let method_name = bytes_to_str(ident.value);
                    // `parent::__construct()`, `self::reset()`: a call on
                    // the class the walk is inside reaches `$this`.
                    let on_this = matches!(
                        sc.class,
                        Expression::Parent(_) | Expression::Self_(_) | Expression::Static(_)
                    ) && scope_reads_through(scope, "$this");
                    if !on_this && !any_argument_has_state(args, scope) {
                        return;
                    }
                    let (effect, is_static) = static_call_effect(sc.class, method_name, scope, ctx);
                    if on_this && !is_static {
                        let effect = if method_name.eq_ignore_ascii_case("__construct") {
                            CallEffect::Changes {
                                impure: false,
                                fluent: false,
                            }
                        } else {
                            effect
                        };
                        // `static::` picks the method by the object's class,
                        // `self::` and `parent::` name it.
                        let dispatch = match sc.class {
                            Expression::Static(_) => Dispatch::Dynamic,
                            _ => Dispatch::Exact,
                        };
                        let writes = (effect.asks_bodies()
                            && scope_holds_property_of(scope, "$this"))
                        .then(|| {
                            callees_this_writes(&static_callees(expr, scope, ctx), dispatch, ctx)
                        })
                        .flatten();
                        let (effect, writes) = effect.on_receiver(writes);
                        push_receiver_invalidation(
                            "$this".to_string(),
                            Some(method_name),
                            expr,
                            effect,
                            writes,
                            out,
                        );
                    }
                    if effect.changes_arguments() {
                        push_argument_invalidations(args, scope, out);
                    }
                }
                Call::Function(fc) => {
                    let Expression::Identifier(ident) = fc.function else {
                        // A callable held in a variable or built on the spot
                        // may be any function, which may change what it is
                        // handed.
                        if any_argument_has_state(args, scope) {
                            push_argument_invalidations(args, scope, out);
                        }
                        return;
                    };
                    if remembers_a_last_error(scope) {
                        out.error_sources
                            .push(bytes_to_str(ident.value()).to_string());
                    }
                    if !any_argument_has_state(args, scope) {
                        return;
                    }
                    let effect =
                        function_call_effect(fc.function, bytes_to_str(ident.value()), ctx);
                    if effect.changes_arguments() {
                        push_argument_invalidations(args, scope, out);
                    }
                }
            }
        }
        _ => {}
    }
}

/// The closure or arrow function written in place that `callee` rebinds,
/// `(function () { … })->bindTo($obj)` or `Closure::bind(fn () => …,
/// $obj)`, and whether it then runs on the caller's `$this`: it does only
/// when bound to `$this` itself.
fn rebound_closure_literal<'b>(
    callee: &'b Expression<'b>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<(&'b Expression<'b>, bool)> {
    let (literal, new_this) = match crate::parser::unwrap_parens(callee) {
        Expression::Call(Call::Method(mc)) => {
            let ClassLikeMemberSelector::Identifier(ident) = &mc.method else {
                return None;
            };
            if !bytes_to_str(ident.value).eq_ignore_ascii_case("bindTo") {
                return None;
            }
            (mc.object, mc.argument_list.arguments.iter().next())
        }
        Expression::Call(Call::StaticMethod(sc)) => {
            let ClassLikeMemberSelector::Identifier(ident) = &sc.method else {
                return None;
            };
            if !bytes_to_str(ident.value).eq_ignore_ascii_case("bind")
                || !ctx
                    .written_names()
                    .static_receiver_class_name(sc.class)
                    .is_some_and(|name| name.eq_ignore_ascii_case("Closure"))
            {
                return None;
            }
            let mut args = sc.argument_list.arguments.iter();
            (args.next()?.value(), args.next())
        }
        _ => return None,
    };
    let literal = crate::parser::unwrap_parens(literal);
    if !matches!(
        literal,
        Expression::Closure(_) | Expression::ArrowFunction(_)
    ) {
        return None;
    }
    let on_this = new_this.is_some_and(|arg| {
        matches!(arg.value(), Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this")
    });
    Some((literal, on_this))
}

/// The global state the call or instantiation `expr` writes (see
/// [`global_state`]), as far as the scope remembers any of it.
///
/// A built-in writes what [`global_state::builtin_function_writes`] lists.
/// Project code is read as writing the superglobals whenever it changes
/// state: a function or method that returns nothing or is declared
/// `@impure`, or a constructor not declared `@pure`.  Which other global
/// state it might write through the built-ins it calls is not followed.
fn call_global_writes(
    expr: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> GlobalWrites {
    let none = GlobalWrites::default();
    // Checked first: the lookups below are the expensive half, and most
    // scopes remember no call result and no superglobal.
    if !global_state::remembers_global_state(scope) {
        return none;
    }
    let superglobals = global_state::remembers_superglobals(scope);
    let user_writes = |writes: bool| {
        if writes {
            GlobalWrites::SUPERGLOBALS
        } else {
            none
        }
    };
    match expr {
        Expression::Instantiation(inst) if superglobals => {
            let Some(cls) = static_receiver_class(inst.class, ctx) else {
                return none;
            };
            if is_builtin_class(&cls, ctx) {
                return none;
            }
            let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
                &cls,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            );
            let pure = match merged.get_method_ci("__construct") {
                None => true,
                Some(ctor) if ctor.is_pure || ctor.is_impure => ctor.is_pure,
                Some(_) => declared_purity(&cls, "__construct", ctx) == Some(true),
            };
            user_writes(!pure)
        }
        Expression::Call(Call::Function(fc)) => {
            let Expression::Identifier(ident) = fc.function else {
                return none;
            };
            let name = bytes_to_str(ident.value());
            if let Some(writes) =
                global_state::builtin_function_writes(name, !fc.argument_list.arguments.is_empty())
            {
                return writes;
            }
            if !superglobals {
                return none;
            }
            let Some(info) = ctx
                .loaders
                .function_loader
                .and_then(|loader| loader(name, fc.function.span().start.offset))
            else {
                return none;
            };
            if is_builtin_function(&info, ctx) {
                return none;
            }
            let changes = info
                .return_type
                .as_ref()
                .is_some_and(|rt| rt.is_void() || rt.is_never())
                || info.is_impure;
            user_writes(changes && !info.is_pure)
        }
        Expression::Call(
            Call::Method(MethodCall { object, method, .. })
            | Call::NullSafeMethod(NullSafeMethodCall { object, method, .. }),
        ) => {
            let ClassLikeMemberSelector::Identifier(ident) = method else {
                return none;
            };
            let method_name = bytes_to_str(ident.value);
            if !superglobals && !global_state::may_be_builtin_method_writer(method_name) {
                return none;
            }
            let class_names = match object {
                Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this" => {
                    subject_class_names("$this", scope, ctx)
                }
                _ => match condition_facts::expr_to_subject_key(object) {
                    Some(key) => subject_class_names(&key, scope, ctx),
                    None => return none,
                },
            };
            let mut writes = none;
            for name in &class_names {
                if let Some(cls) = (ctx.file.class_loader)(Fqn::new(name)) {
                    writes.merge(class_method_global_writes(
                        &cls,
                        method_name,
                        false,
                        superglobals,
                        scope,
                        ctx,
                    ));
                }
            }
            writes
        }
        Expression::Call(Call::StaticMethod(sc)) => {
            let ClassLikeMemberSelector::Identifier(ident) = &sc.method else {
                return none;
            };
            let method_name = bytes_to_str(ident.value);
            if !superglobals && !global_state::may_be_builtin_method_writer(method_name) {
                return none;
            }
            match static_receiver_class(sc.class, ctx) {
                Some(cls) => {
                    class_method_global_writes(&cls, method_name, true, superglobals, scope, ctx)
                }
                None => none,
            }
        }
        _ => none,
    }
}

/// [`call_global_writes`] for a call of `method_name` on an instance of
/// `cls` (or on `cls` itself).
fn class_method_global_writes(
    cls: &crate::types::ClassInfo,
    method_name: &str,
    through_class: bool,
    superglobals: bool,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> GlobalWrites {
    if is_builtin_class(cls, ctx) {
        return global_state::builtin_method_writes(&cls.fqn(), method_name).unwrap_or_default();
    }
    if superglobals
        && class_method_effect(cls, method_name, through_class, scope, ctx)
            .0
            .changes_arguments()
    {
        return GlobalWrites::SUPERGLOBALS;
    }
    GlobalWrites::default()
}

/// Whether `cls` is one of PHP's own classes, described by an embedded stub
/// rather than declared in the project.
fn is_builtin_class(cls: &crate::types::ClassInfo, ctx: &ForwardWalkCtx<'_>) -> bool {
    let Some(backend) = ctx.file.backend else {
        return false;
    };
    crate::stubs::is_builtin_class(backend, &cls.fqn())
}

/// Whether `info` is one of PHP's own functions.  PHP cannot redeclare one,
/// so a declaration of it in the project is a stub or a polyfill.
fn is_builtin_function(info: &crate::types::FunctionInfo, ctx: &ForwardWalkCtx<'_>) -> bool {
    let Some(backend) = ctx.file.backend else {
        return false;
    };
    let index = backend.stub_function_index.read();
    match info.namespace.as_deref() {
        Some(ns) => index.contains_key(format!("{ns}\\{}", info.name).as_str()),
        None => index.contains_key(info.name.as_str()),
    }
}

/// Walk a closure body that is provably invoked before the enclosing call
/// returns for the calls inside it, feeding into the same collector as if
/// the body were inlined at the call site.
///
/// `scope` is the scope the body runs against: the caller's, or, when the
/// callee binds the closure to another object (`this_is_callers` false),
/// the caller's with `$this` rebound.
///
/// `$this` is captured implicitly (unless the closure is `static` or bound
/// to another object) and a `use (…)` variable by name, so both are
/// exactly the scope keys the outer scope already tracks under; no capture
/// translation is needed.  But a bare variable inside the closure body
/// that names neither is not a capture at all, only a same-spelled local
/// of its own (PHP closures see no outer variable without `use`) —
/// `function () { $s = new self(); $s->stop(); }` calls `stop()` on a
/// fresh object, not whatever the caller's `$s` was, so an invalidation on
/// anything but a captured name is dropped rather than applied to the
/// outer scope's variable of the same spelling.  What a call does to state
/// no variable holds (the stat cache, the last error) reaches the caller
/// whatever the closure captures.
fn collect_closure_invalidations<'b>(
    closure: &'b Closure<'b>,
    scope: &ScopeState,
    this_is_callers: bool,
    ctx: &ForwardWalkCtx<'_>,
    out: &mut Invalidations,
) {
    let mut captured: Vec<String> = closure
        .use_clause
        .as_ref()
        .map(|use_clause| {
            use_clause
                .variables
                .iter()
                .map(|use_var| bytes_to_str(use_var.variable.name).to_string())
                .collect()
        })
        .unwrap_or_default();
    if this_is_callers && closure.r#static.is_none() {
        captured.push("$this".to_string());
    }
    if captured.is_empty() && !global_state::remembers_global_state(scope) {
        return;
    }

    let mut closure_out = Invalidations::default();
    collect_call_invalidations_in_stmts(
        closure.body.statements.as_slice(),
        scope,
        ctx,
        &mut closure_out,
    );
    merge_body_invalidations(closure_out, out, |subject| {
        captured
            .iter()
            .any(|name| subject == name || condition_facts::key_reads_variable(subject, name))
    });
}

/// [`collect_closure_invalidations`] for an arrow function, which captures
/// every variable of the scope it is written in by value.  A captured
/// object is still the same object, so what the body does to one reaches
/// the caller's; its parameters are its own.
fn collect_arrow_function_invalidations<'b>(
    arrow: &'b ArrowFunction<'b>,
    scope: &ScopeState,
    this_is_callers: bool,
    ctx: &ForwardWalkCtx<'_>,
    out: &mut Invalidations,
) {
    let own: Vec<&str> = arrow
        .parameter_list
        .parameters
        .iter()
        .map(|param| bytes_to_str(param.variable.name))
        .collect();
    let this_is_callers = this_is_callers && arrow.r#static.is_none();
    let mut body_out = Invalidations::default();
    collect_call_invalidations(arrow.expression, scope, ctx, &mut body_out);
    merge_body_invalidations(body_out, out, |subject| {
        let reads =
            |name: &str| subject == name || condition_facts::key_reads_variable(subject, name);
        !own.iter().any(|name| reads(name)) && (this_is_callers || !reads("$this"))
    });
}

/// Add what a closure body run at the call site invalidates to `out`,
/// keeping only what reaches the caller through a subject `captured`
/// accepts.  What a call does to state no variable holds (the stat cache,
/// the last error) reaches the caller whatever the closure captures.
fn merge_body_invalidations(
    body: Invalidations,
    out: &mut Invalidations,
    captured: impl Fn(&str) -> bool,
) {
    out.objects.extend(
        body.objects
            .into_iter()
            .filter(|invalidation| captured(&invalidation.subject)),
    );
    for key in body.written {
        if captured(&key) && !out.written.contains(&key) {
            out.written.push(key);
        }
    }
    out.global.merge(body.global);
    out.error_sources.extend(body.error_sources);
}

/// Record the property path an assignment or an increment writes, when
/// `target` is one (`$this->items`, or through it, `$this->items['k'][]`).
fn push_written_property(target: &Expression<'_>, out: &mut Invalidations) {
    let mut target = crate::parser::unwrap_parens(target);
    loop {
        match target {
            Expression::ArrayAccess(access) => target = access.array,
            Expression::ArrayAppend(append) => target = append.array,
            Expression::Access(Access::Property(_) | Access::NullSafeProperty(_)) => break,
            _ => return,
        }
    }
    if let Some(key) = condition_facts::expr_to_subject_key(target)
        && !out.written.contains(&key)
    {
        out.written.push(key);
    }
}

/// [`collect_closure_invalidations`] for `closure`, passed as argument
/// `arg_idx` of `call`, which runs it before returning.
///
/// A callee that binds the closure's `$this` (`@param-closure-this`) runs
/// the body on that object rather than on the caller's `$this`, so a call
/// on `$this` there is looked up on the bound class, and changes nothing
/// the caller knows about its own `$this`.
fn collect_argument_closure_invalidations<'b>(
    call: &Call<'b>,
    arg_idx: usize,
    closure: &'b Closure<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    out: &mut Invalidations,
) {
    if closure.r#static.is_none()
        && let Some(bound) = this_bound_elsewhere(call, arg_idx, scope, ctx)
    {
        let rebound = super::closures::rebind_this(scope, bound);
        collect_closure_invalidations(closure, &rebound, false, ctx, out);
        return;
    }
    collect_closure_invalidations(closure, scope, true, ctx, out);
}

/// What the callee of `call` binds `$this` to in the closure passed as
/// argument `arg_idx`, when that is an object other than the `$this` of
/// `scope`.
///
/// A callee binding it to the very instance it was called on
/// (`@param-closure-this $this`, called on `$this`) leaves the closure
/// with the caller's own `$this`.
fn this_bound_elsewhere(
    call: &Call<'_>,
    arg_idx: usize,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let bound = super::closures::closure_this_argument_types(call, arg_idx, scope, ctx)?;
    // `$this(C)` is the instance the enclosing method runs on, which is the
    // scope's `$this` unless the scope is itself a closure bound elsewhere.
    let same_instance = !scope.rebound_this
        && bound
            .iter()
            .any(|rt| matches!(rt.type_string.kind(), TypeKind::ThisType(..)));
    (!same_instance).then_some(bound)
}

/// What invoking the closure or arrow function `expr` does to its
/// captures, computed once at the point it is assigned to a variable so
/// [`process_call_effects`] can apply it later without the body in view
/// (`$cb = function () { $this->stop(); }; call_user_func($cb);`).  `None`
/// when `expr` is neither.
///
/// What it does to the objects it captures and to static properties is
/// recorded, not what it does to other state no variable holds (the stat
/// cache, the last error).
pub(crate) fn closure_literal_effects<'b>(
    expr: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ClosureEffects> {
    let mut invalidations = Invalidations::default();
    match crate::parser::unwrap_parens(expr) {
        Expression::Closure(closure) => {
            collect_closure_invalidations(closure, scope, true, ctx, &mut invalidations)
        }
        Expression::ArrowFunction(arrow) => {
            collect_arrow_function_invalidations(arrow, scope, true, ctx, &mut invalidations)
        }
        _ => return None,
    }
    let written = invalidations
        .written
        .iter()
        .map(|key| ClosureCaptureEffect {
            subject: atom(key),
            made: None,
            members: false,
            method: None,
            written: true,
        });
    let captures = invalidations
        .objects
        .iter()
        .map(|inv| ClosureCaptureEffect {
            subject: atom(&inv.subject),
            made: inv.made.as_deref().map(atom),
            members: inv.members,
            method: inv.method.as_deref().map(atom),
            written: false,
        })
        .chain(written)
        .collect();
    Some(ClosureEffects {
        captures,
        statics: closure_literal_statics(expr, ctx).unwrap_or_default(),
        offset: crate::parser::unwrap_parens(expr).span().start.offset,
    })
}

fn collect_call_invalidations_in_stmts<'b>(
    stmts: &'b [Statement<'b>],
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    out: &mut Invalidations,
) {
    for stmt in stmts {
        collect_call_invalidations_in_stmt(stmt, scope, ctx, out);
    }
}

/// [`collect_call_invalidations`] for a statement, recursing into whatever
/// nested statements and conditions it carries.  Mirrors the coverage of
/// [`super::assignment_deps::collect_assignment_deps`], plus `return` and
/// `echo`, which commonly carry the call a closure exists to make.
fn collect_call_invalidations_in_stmt<'b>(
    stmt: &'b Statement<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    out: &mut Invalidations,
) {
    match stmt {
        Statement::Expression(expr_stmt) => {
            collect_call_invalidations(expr_stmt.expression, scope, ctx, out);
        }
        Statement::Return(ret) => {
            if let Some(val) = ret.value {
                collect_call_invalidations(val, scope, ctx, out);
            }
        }
        Statement::Echo(echo) => {
            for value in echo.values.iter() {
                collect_call_invalidations(value, scope, ctx, out);
            }
        }
        Statement::EchoTag(echo) => {
            for value in echo.values.iter() {
                collect_call_invalidations(value, scope, ctx, out);
            }
        }
        Statement::Block(block) => {
            collect_call_invalidations_in_stmts(block.statements.as_slice(), scope, ctx, out);
        }
        Statement::If(if_stmt) => {
            collect_call_invalidations(if_stmt.condition, scope, ctx, out);
            collect_call_invalidations_in_stmts(if_stmt.body.statements(), scope, ctx, out);
            for (condition, stmts) in if_stmt.body.else_if_clauses() {
                collect_call_invalidations(condition, scope, ctx, out);
                collect_call_invalidations_in_stmts(stmts, scope, ctx, out);
            }
            if let Some(stmts) = if_stmt.body.else_statements() {
                collect_call_invalidations_in_stmts(stmts, scope, ctx, out);
            }
        }
        Statement::Try(try_stmt) => {
            collect_call_invalidations_in_stmts(
                try_stmt.block.statements.as_slice(),
                scope,
                ctx,
                out,
            );
            for catch in try_stmt.catch_clauses.iter() {
                collect_call_invalidations_in_stmts(
                    catch.block.statements.as_slice(),
                    scope,
                    ctx,
                    out,
                );
            }
            if let Some(ref finally) = try_stmt.finally_clause {
                collect_call_invalidations_in_stmts(
                    finally.block.statements.as_slice(),
                    scope,
                    ctx,
                    out,
                );
            }
        }
        Statement::Switch(switch) => {
            collect_call_invalidations(switch.expression, scope, ctx, out);
            for case in switch.body.cases().iter() {
                if let Some(condition) = case.expression() {
                    collect_call_invalidations(condition, scope, ctx, out);
                }
                collect_call_invalidations_in_stmts(case.statements(), scope, ctx, out);
            }
        }
        Statement::Foreach(f) => {
            collect_call_invalidations(f.expression, scope, ctx, out);
            collect_call_invalidations_in_stmts(f.body.statements(), scope, ctx, out);
        }
        Statement::While(w) => {
            collect_call_invalidations(w.condition, scope, ctx, out);
            collect_call_invalidations_in_stmts(w.body.statements(), scope, ctx, out);
        }
        Statement::For(f) => {
            for condition in f.conditions.iter() {
                collect_call_invalidations(condition, scope, ctx, out);
            }
            collect_call_invalidations_in_stmts(f.body.statements(), scope, ctx, out);
        }
        Statement::DoWhile(dw) => {
            collect_call_invalidations_in_stmt(dw.statement, scope, ctx, out);
            collect_call_invalidations(dw.condition, scope, ctx, out);
        }
        _ => {}
    }
}

/// Record what `effect` invalidates on the receiver of the call `call`.
///
/// `writes` are the properties of the receiver the call may change, when
/// the bodies it runs say which.
fn push_receiver_invalidation(
    receiver: String,
    method: Option<&str>,
    call: &Expression<'_>,
    effect: CallEffect,
    writes: Option<ThisWrites>,
    out: &mut Invalidations,
) {
    let members = match effect {
        CallEffect::None | CallEffect::Maybe | CallEffect::WritesArguments => return,
        CallEffect::Unknown => false,
        CallEffect::Changes { .. } => true,
    };
    let made = if effect.forgets_own_result() {
        None
    } else {
        condition_facts::expr_to_subject_key(call)
    };
    push_unique(
        out,
        Invalidation {
            subject: receiver,
            made,
            members,
            method: method.map(str::to_string),
            writes,
        },
    );
}

/// The properties of `$this` that calling any of `callees` on it may
/// change, `None` when it may change any (see
/// [`static_writes::this_writes`]).
fn callees_this_writes(
    callees: &[StaticCallee],
    dispatch: Dispatch,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<ThisWrites> {
    let backend = ctx.file.backend?;
    let (first, rest) = callees.split_first()?;
    let mut writes = static_writes::this_writes(backend, *first, dispatch)?;
    for callee in rest {
        let more = static_writes::this_writes(backend, *callee, dispatch)?;
        writes = Rc::new(writes.join(&more));
    }
    Some(writes)
}

/// Record that every argument with something recorded through it may have
/// changed.  A scalar passed by value cannot change, and one passed by
/// reference is rewritten by the by-reference pass, so only what is read
/// through an argument (its properties and calls) is at stake.
fn push_argument_invalidations(
    args: &ArgumentList<'_>,
    scope: &ScopeState,
    out: &mut Invalidations,
) {
    for arg in args.arguments.iter() {
        let Some(key) = condition_facts::expr_to_subject_key(arg.value()) else {
            continue;
        };
        if !scope_reads_through(scope, &key) {
            continue;
        }
        push_unique(
            out,
            Invalidation {
                subject: key,
                made: None,
                members: true,
                method: None,
                writes: None,
            },
        );
    }
}

/// Apply what invoking the closure literal `var_name` was last assigned
/// was proven to do, recorded by [`closure_literal_effects`] at
/// the assignment that put it there.  A no-op when the variable never held
/// a closure literal, or the closure it held had nothing worth recording.
///
/// What the closure did to `$this` is left out when `this_is_callers` is
/// false: the callee runs it bound to another object.
fn apply_stored_closure_effects(
    scope: &ScopeState,
    var_name: &str,
    this_is_callers: bool,
    out: &mut Invalidations,
) {
    for effect in scope.closure_capture_effects(var_name) {
        if !this_is_callers
            && (effect.subject.as_str() == "$this"
                || condition_facts::key_reads_variable(&effect.subject, "$this"))
        {
            continue;
        }
        if effect.written {
            if !out.written.iter().any(|key| key == effect.subject.as_str()) {
                out.written.push(effect.subject.to_string());
            }
            continue;
        }
        push_unique(
            out,
            Invalidation {
                subject: effect.subject.to_string(),
                made: effect.made.as_ref().map(|m| m.to_string()),
                members: effect.members,
                method: effect.method.as_ref().map(|m| m.to_string()),
                writes: None,
            },
        );
    }
}

fn push_unique(out: &mut Invalidations, invalidation: Invalidation) {
    if let Some(existing) = out
        .objects
        .iter_mut()
        .find(|i| i.subject == invalidation.subject && i.made == invalidation.made)
    {
        // Only the call results go for an invalidation that leaves the
        // members, as for a call that writes none of them.
        let writes_of = |i: &Invalidation| match i.members {
            true => i.writes.clone(),
            false => Some(ThisWrites::default()),
        };
        existing.writes = match (writes_of(existing), writes_of(&invalidation)) {
            (Some(a), Some(b)) => Some(Rc::new(a.join(&b))),
            _ => None,
        };
        existing.members |= invalidation.members;
        // Passed as an argument as well as called on: the callee it was
        // passed to may write anything.
        if existing.method != invalidation.method {
            existing.method = None;
        }
    } else {
        out.objects.push(invalidation);
    }
}

/// Whether any argument has something recorded through it.
fn any_argument_has_state(args: &ArgumentList<'_>, scope: &ScopeState) -> bool {
    scope_tracks_paths(scope)
        && args.arguments.iter().any(|arg| {
            condition_facts::expr_to_subject_key(arg.value())
                .is_some_and(|key| scope_reads_through(scope, &key))
        })
}

/// Whether the scope holds anything [`scope_reads_through`] could find,
/// for any subject.
fn scope_tracks_paths(scope: &ScopeState) -> bool {
    scope.locals.compound_keys().next().is_some()
        || scope.assertions.values().any(|checks| !checks.is_empty())
}

/// Whether the scope holds anything a call could invalidate: what
/// [`scope_tracks_paths`] looks for, or a proof about some key, which
/// [`ScopeState::invalidate_receiver_state`] drops along with the keys.
fn scope_holds_call_state(scope: &ScopeState) -> bool {
    scope_tracks_paths(scope)
        || !scope.non_null_implications.is_empty()
        || !scope.implied_narrowings.is_empty()
}

/// Whether the scope holds any synthetic key read through `subject`, or
/// through another name that may hold the same object.
fn scope_reads_through(scope: &ScopeState, subject: &str) -> bool {
    reads_through(scope, subject)
        || (scope.object_aliases.is_some()
            && scope
                .object_aliases_of(subject)
                .iter()
                .any(|(alias, _)| reads_through(scope, alias)))
}

/// Whether the scope holds something about a property of `subject` (or of
/// an alias of it), which is all a summary of what a call writes can keep:
/// what is held about a call's result is forgotten anyway.
fn scope_holds_property_of(scope: &ScopeState, subject: &str) -> bool {
    let holds = |subject: &str| {
        let property_of = |key: &str| {
            key.strip_prefix(subject)
                .and_then(|rest| rest.strip_prefix("->"))
                .is_some_and(|rest| {
                    let name = rest
                        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .map_or(rest, |end| &rest[..end]);
                    !name.is_empty() && !rest[name.len()..].starts_with('(')
                })
        };
        scope.locals.compound_keys().any(|k| property_of(k))
            || scope
                .assertions
                .values()
                .any(|checks| checks.iter().any(|c| property_of(&c.subject)))
    };
    holds(subject)
        || (scope.object_aliases.is_some()
            && scope
                .object_aliases_of(subject)
                .iter()
                .any(|(alias, _)| holds(alias)))
}

/// [`scope_reads_through`] for `subject` alone.
fn reads_through(scope: &ScopeState, subject: &str) -> bool {
    let reads = |key: &str| {
        key != subject
            && crate::type_engine::type_ops::condition_facts::key_reads_variable(key, subject)
    };
    scope.locals.compound_keys().any(|k| reads(k))
        || scope
            .assertions
            .values()
            .any(|checks| checks.iter().any(|c| reads(&c.subject)))
}

/// The object whose property the assignment `expr` writes, as a scope key:
/// `$x` for `$x->prop = …` and for `$x->prop['k'][] = …`.
fn written_object(expr: &Expression<'_>) -> Option<String> {
    let Expression::Assignment(assignment) = crate::parser::unwrap_parens(expr) else {
        return None;
    };
    let mut target = assignment.lhs;
    loop {
        match target {
            Expression::ArrayAccess(access) => target = access.array,
            Expression::ArrayAppend(append) => target = append.array,
            Expression::Access(Access::Property(pa)) => {
                return condition_facts::expr_to_subject_key(pa.object);
            }
            Expression::Access(Access::NullSafeProperty(pa)) => {
                return condition_facts::expr_to_subject_key(pa.object);
            }
            _ => return None,
        }
    }
}

/// The keys of `subject`'s properties that the scope records and that the
/// call cannot have written.
///
/// A readonly property is set once.  A private one is only reachable from
/// its own class, so a method the class inherits (`parent::reset()`, or a
/// `void` helper a base class declares) leaves it alone; PHPStan keeps both.
fn untouched_property_keys(
    subject: &str,
    method: Option<&str>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<String> {
    let prefix = format!("{subject}->");
    let props: Vec<&str> = scope
        .locals
        .compound_keys()
        .filter_map(|key| key.strip_prefix(prefix.as_str()))
        .filter(|prop| prop.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .collect();
    if props.is_empty() {
        return Vec::new();
    }
    let classes: Vec<Arc<crate::types::ClassInfo>> = subject_class_names(subject, scope, ctx)
        .iter()
        .filter_map(|name| (ctx.file.class_loader)(Fqn::new(name)))
        .collect();
    if classes.is_empty() {
        return Vec::new();
    }
    props
        .into_iter()
        .filter(|prop| {
            classes.iter().all(|cls| {
                let private_out_of_reach = method.is_some_and(|m| {
                    cls.properties.iter().any(|p| {
                        p.name.as_str() == *prop
                            && p.visibility == crate::types::Visibility::Private
                    }) && inherits_method(cls, m, ctx)
                });
                if private_out_of_reach {
                    return true;
                }
                {
                    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
                        cls,
                        ctx.file.class_loader,
                        ctx.resolved_class_cache,
                    );
                    merged
                        .get_property(prop)
                        .is_some_and(|p| p.is_readonly || merged.is_readonly)
                }
            })
        })
        .map(|prop| format!("{prefix}{prop}"))
        .collect()
}

/// Whether `cls` gets `method` from an ancestor rather than declaring it:
/// no definition of its own or from a trait, but one up the parent chain.
///
/// A method only its docblock declares (`@method $this reset()`) belongs to
/// the class, which is why this asks the parents rather than looking for
/// the method among the class's parsed ones.
fn inherits_method(cls: &crate::types::ClassInfo, method: &str, ctx: &ForwardWalkCtx<'_>) -> bool {
    if declares_method(cls, method, ctx) {
        return false;
    }
    let Some(parent) = cls
        .parent_class
        .as_ref()
        .and_then(|p| (ctx.file.class_loader)(Fqn::new(p)))
    else {
        return false;
    };
    condition_facts::find_method_in_chain_where(
        &parent,
        method,
        ctx.file.class_loader,
        &|_| true,
        &mut Vec::new(),
        0,
    )
    .is_some()
}

/// Whether `cls` declares `method` itself, directly or through a trait it
/// uses (a trait method runs as the class's own).
fn declares_method(cls: &crate::types::ClassInfo, method: &str, ctx: &ForwardWalkCtx<'_>) -> bool {
    fn walk(
        cls: &crate::types::ClassInfo,
        method: &str,
        ctx: &ForwardWalkCtx<'_>,
        visited: &mut Vec<crate::atom::Atom>,
    ) -> bool {
        if cls
            .methods
            .iter()
            .any(|m| m.name.eq_ignore_ascii_case(method))
        {
            return true;
        }
        cls.used_traits.iter().any(|name| {
            if visited.contains(name) {
                return false;
            }
            visited.push(*name);
            (ctx.file.class_loader)(Fqn::new(name)).is_some_and(|t| walk(&t, method, ctx, visited))
        })
    }
    walk(cls, method, ctx, &mut Vec::new())
}

/// The classes the scope says `subject` may be an instance of.
///
/// `$this` is an instance of the class the walk is inside, unless the
/// closure being walked is bound to another object, whose class the scope
/// holds for it.
fn subject_class_names(subject: &str, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) -> Vec<String> {
    if subject == "$this" && !scope.rebound_this {
        return vec![ctx.current_class.fqn().to_string()];
    }
    // Nothing assigns a global constant, so the scope only holds one a check
    // was written on; its declaration says what it is otherwise.
    let declared;
    let types = match scope.get(subject) {
        [] if subject.starts_with('\\') => {
            declared = super::cond_narrowing::declared_key_type(subject, scope, ctx);
            &declared
        }
        from_scope => from_scope,
    };
    types
        .iter()
        .filter_map(|rt| rt.type_string.base_name().map(str::to_owned))
        .collect()
}

/// What calling `object->method_name()` does.
///
/// Three signals, in order of authority, the same ones PHPStan reads
/// (`MethodReflection::hasSideEffects()`): a method that returns nothing
/// was called for its effect; `@pure` / `@impure` (and their `phpstan-` and
/// `psalm-` spellings, on the method or the one it overrides) say outright;
/// and a method that returns `$this` is a fluent setter.  Anything else
/// computes a value, and changes only what its body is seen to write
/// ([`CallEffect::Maybe`]).
fn method_call_effect(
    object: &Expression<'_>,
    method_name: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> CallEffect {
    let class_names: Vec<String> = match object {
        Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this" => {
            subject_class_names("$this", scope, ctx)
        }
        _ => {
            let Some(key) = condition_facts::expr_to_subject_key(object) else {
                return CallEffect::Unknown;
            };
            subject_class_names(&key, scope, ctx)
        }
    };
    if class_names.is_empty() {
        return CallEffect::Unknown;
    }
    class_names
        .iter()
        .map(|name| match (ctx.file.class_loader)(Fqn::new(name)) {
            Some(cls) => class_method_effect(&cls, method_name, false, scope, ctx).0,
            None => CallEffect::Unknown,
        })
        .reduce(CallEffect::join)
        .unwrap_or(CallEffect::Unknown)
}

/// What calling `Class::method_name()` does, and whether the method is
/// static (a static method has no `$this` to change).
fn static_call_effect(
    class: &Expression<'_>,
    method_name: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> (CallEffect, bool) {
    let Some(cls) = static_receiver_class(class, ctx) else {
        return (CallEffect::Unknown, false);
    };
    class_method_effect(&cls, method_name, true, scope, ctx)
}

/// [`method_call_effect`] for one class, plus whether the method is static.
fn class_method_effect(
    cls: &crate::types::ClassInfo,
    method_name: &str,
    through_class: bool,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> (CallEffect, bool) {
    let private_owner = ctx
        .private_member_owner(
            cls,
            AccessedMember::method(method_name, through_class),
            Some(scope),
        )
        .and_then(|owner| owner.class_info);
    let cls = private_owner.as_deref().unwrap_or(cls);
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        cls,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    let Some(method) = merged.get_method_ci(method_name) else {
        return (CallEffect::Unknown, false);
    };
    let purity = if method.is_pure || method.is_impure {
        Some(method.is_pure)
    } else {
        declared_purity(cls, method_name, ctx)
    };
    let returns = method.return_type.as_ref();
    let effect = if !method_name.eq_ignore_ascii_case("__construct")
        && returns.is_some_and(|rt| rt.is_void() || rt.is_never())
    {
        if purity.is_none() && writes_only_arguments(cls, method_name, ctx) {
            CallEffect::WritesArguments
        } else {
            CallEffect::Changes {
                impure: purity == Some(false),
                fluent: false,
            }
        }
    } else {
        match purity {
            Some(true) => CallEffect::None,
            Some(false) => CallEffect::Changes {
                impure: true,
                fluent: false,
            },
            None if returns.is_some_and(returns_this) => CallEffect::Changes {
                impure: false,
                fluent: true,
            },
            None => CallEffect::Maybe,
        }
    };
    (effect, method.is_static)
}

/// Built-in methods that return nothing because they write to an object
/// they are handed, not to their receiver.  PHPStan's list
/// (`functionMetadata.php`, the class methods that write only their
/// arguments).
const ARGUMENT_WRITING_BUILTIN_METHODS: &[(&str, &str)] = &[("ReflectionProperty", "setRawValue")];

/// Whether the `method_name` that `cls` has is one of
/// [`ARGUMENT_WRITING_BUILTIN_METHODS`], inherited rather than overridden.
fn writes_only_arguments(
    cls: &crate::types::ClassInfo,
    method_name: &str,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    // The name is checked first: finding where the method is declared
    // walks the class's ancestors.
    if !ARGUMENT_WRITING_BUILTIN_METHODS
        .iter()
        .any(|(_, method)| method.eq_ignore_ascii_case(method_name))
    {
        return false;
    }
    let Some((_, owner)) = condition_facts::find_method_in_chain_where(
        cls,
        method_name,
        ctx.file.class_loader,
        &|_| true,
        &mut Vec::new(),
        0,
    ) else {
        return false;
    };
    ARGUMENT_WRITING_BUILTIN_METHODS
        .iter()
        .any(|(class, method)| {
            class.eq_ignore_ascii_case(&owner) && method.eq_ignore_ascii_case(method_name)
        })
        && (ctx.file.class_loader)(Fqn::new(&owner)).is_some_and(|cls| is_builtin_class(&cls, ctx))
}

/// What calling the function `name` does: the same signals as a method,
/// minus the fluent one.  A function that cannot be found changes nothing
/// the walker would drop, since nothing it was handed is known to change.
fn function_call_effect(
    function: &Expression<'_>,
    name: &str,
    ctx: &ForwardWalkCtx<'_>,
) -> CallEffect {
    let Some(loader) = ctx.loaders.function_loader else {
        return CallEffect::None;
    };
    let Some(info) = loader(name, function.span().start.offset) else {
        return CallEffect::None;
    };
    if info
        .return_type
        .as_ref()
        .is_some_and(|rt| rt.is_void() || rt.is_never())
    {
        return CallEffect::Changes {
            impure: info.is_impure,
            fluent: false,
        };
    }
    if info.is_impure && !info.is_pure {
        return CallEffect::Changes {
            impure: true,
            fluent: false,
        };
    }
    CallEffect::None
}

/// Whether the definition of `method_name` closest to `cls` that says so
/// declares it pure (`Some(true)`) or impure (`Some(false)`).
///
/// An override without a tag keeps the promise of the method it overrides,
/// the way PHPStan reads it.
fn declared_purity(
    cls: &crate::types::ClassInfo,
    method_name: &str,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<bool> {
    condition_facts::find_method_in_chain_where(
        cls,
        method_name,
        ctx.file.class_loader,
        &|m| m.is_pure || m.is_impure,
        &mut Vec::new(),
        0,
    )
    .map(|(method, _)| method.is_pure)
}

/// Whether a return type is `$this`, the fluent-setter signature.
fn returns_this(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::ThisType(..) => true,
        TypeKind::Named(name) => name.eq_ignore_ascii_case("$this"),
        _ => false,
    }
}

/// The class a static receiver (`Foo::`, `self::`, `new Foo`) names.
fn static_receiver_class(
    expr: &Expression<'_>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Arc<crate::types::ClassInfo>> {
    if let Expression::Parenthesized(inner) = expr {
        return static_receiver_class(inner.expression, ctx);
    }
    let name = ctx.written_names().static_receiver_class_name(expr)?;
    (ctx.file.class_loader)(Fqn::new(&name))
}
