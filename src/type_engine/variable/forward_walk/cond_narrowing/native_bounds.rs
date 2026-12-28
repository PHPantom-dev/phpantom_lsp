//! What PHP itself guarantees about a value whose type a docblock declares.
//!
//! PHP does not check a `@return`, `@var` or `@param` tag, so a check that
//! contradicts one guards against it being wrong.  Whether the branch such
//! a check guards can run depends on what the native declarations allow,
//! which is worked out here where a value enters the scope and kept in
//! [`ScopeState::native_bounds`].

use super::*;
use crate::type_engine::call_resolution::OutParamCallee;
use crate::types::{ClassInfo, FunctionInfo};

/// What PHP guarantees about the value of `expr`, which the walk resolved
/// to `types`, or `None` when that type is not one only a docblock
/// declares.
///
/// `scope` is the one the expression was evaluated in.
pub(crate) fn native_bound_of_value(
    expr: &Expression<'_>,
    types: &[ResolvedType],
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    // Nothing contradicts a type that allows everything.
    if types.iter().any(|rt| rt.type_string.is_mixed()) {
        return None;
    }
    let of = |expr: &Expression<'_>| native_bound_of_value(expr, &[], scope, ctx);
    // One of several expressions is the value.  Where one of them is only
    // documented, PHP guarantees what it guarantees about that one, or
    // whatever type another gave the whole.
    let one_of = |arms: &[&Expression<'_>]| {
        let bounds: Vec<Option<PhpType>> = arms.iter().map(|arm| of(arm)).collect();
        join_bounds(bounds, types)
    };
    match unwrap_parens(expr) {
        Expression::Variable(Variable::Direct(dv)) => {
            scope.native_bound(bytes_to_str(dv.name)).cloned()
        }
        Expression::Assignment(assignment) if assignment.operator.is_assign() => of(assignment.rhs),
        Expression::Clone(clone) => of(clone.object),
        Expression::UnaryPrefix(prefix)
            if matches!(
                prefix.operator,
                mago_syntax::cst::unary::UnaryPrefixOperator::ErrorControl(_)
            ) =>
        {
            of(prefix.operand)
        }
        Expression::Conditional(conditional) => one_of(&[
            conditional.then.unwrap_or(conditional.condition),
            conditional.r#else,
        ]),
        Expression::Binary(binary)
            if matches!(binary.operator, BinaryOperator::NullCoalesce(_)) =>
        {
            one_of(&[binary.lhs, binary.rhs])
        }
        Expression::Match(matched) => {
            let arms: Vec<&Expression<'_>> =
                matched.arms.iter().map(|arm| arm.expression()).collect();
            one_of(&arms)
        }
        Expression::Call(Call::Function(call)) => {
            let Expression::Identifier(ident) = call.function else {
                // A callable a docblock describes returns what the docblock
                // says it does.
                return of(call.function).map(|_| PhpType::mixed());
            };
            let function = (ctx.loaders.function_loader?)(
                bytes_to_str(ident.value()),
                call.function.span().start.offset,
            )?;
            function_return_bound(function, ctx, || {
                call.argument_list
                    .arguments
                    .iter()
                    .any(|arg| of(arg.value()).is_some())
            })
        }
        Expression::Call(Call::Method(call)) => method_call_bound(
            &call.method,
            &receiver_classes(call.object, scope, ctx),
            false,
            types,
            scope,
            ctx,
        ),
        Expression::Call(Call::NullSafeMethod(call)) => method_call_bound(
            &call.method,
            &receiver_classes(call.object, scope, ctx),
            false,
            types,
            scope,
            ctx,
        ),
        Expression::Call(Call::StaticMethod(call)) => method_call_bound(
            &call.method,
            &static_receiver_classes(call.class, scope, ctx),
            true,
            types,
            scope,
            ctx,
        ),
        read @ (Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_),
        )
        | Expression::ArrayAccess(_)) => match condition_facts::expr_to_subject_key(read) {
            Some(key) => key_bound(&key, scope, ctx),
            None => match read {
                Expression::ArrayAccess(access) => of(access.array).map(|_| PhpType::mixed()),
                _ => None,
            },
        },
        _ => None,
    }
}

/// What PHP guarantees about the value the scope key `key` reads, from what
/// the scope recorded for it or, where it holds no such value, from its
/// declaration.
fn key_bound(key: &str, scope: &ScopeState, ctx: &ForwardWalkCtx<'_>) -> Option<PhpType> {
    if scope.get(key).is_empty() {
        declared_key_bound(key, scope, ctx)
    } else {
        scope.native_bound(key).cloned()
    }
}

/// What PHP guarantees about the value [`declared_key_type`] gives `key`,
/// or `None` when that type is not one only a docblock declares.
pub(super) fn declared_key_bound(
    key: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    if key.ends_with(']') {
        // A native `array` says nothing about its entries, and what an
        // object hands back for an offset is up to its `offsetGet()`.
        let (base, _) = condition_facts::split_trailing_bracket(key)?;
        let unchecked = key_bound(base, scope, ctx).is_some()
            || receiver_types(base, scope, ctx)
                .iter()
                .any(|rt| rt.class_info.is_some());
        return unchecked.then(PhpType::mixed);
    }
    if key.contains("->") {
        let (head, is_call) = match key.strip_suffix("()") {
            Some(head) => (head, true),
            None => (key, false),
        };
        let (object, member) = head.rsplit_once("->")?;
        let receiver = receiver_types(object, scope, ctx);
        let owners = receiver.iter().filter_map(|rt| rt.class_info.as_deref());
        let bounds = if is_call {
            owners
                .map(|owner| method_return_bound(owner, member, false, scope, ctx))
                .collect()
        } else {
            owners
                .map(|owner| property_bound(owner, member, false, scope, ctx))
                .collect()
        };
        return join_bounds(bounds, &[]);
    }
    let (class_key, property) = split_static_property_key(key)?;
    if matches!(class_key, "self" | "static") {
        return property_bound(ctx.current_class, property, true, scope, ctx);
    }
    let class = match class_key {
        "parent" => ctx.current_class.parent_class?.to_string(),
        written => ctx.written_names().resolve_class(written),
    };
    let owner = (ctx.file.class_loader)(crate::class_lookup::Fqn::new(&class))?;
    property_bound(&owner, property, true, scope, ctx)
}

/// The bound of a value that is one of several, given the bound of each:
/// `None` when every one is certain.  One that is certain adds `types`, the
/// type the whole resolved to, which covers it.
fn join_bounds(bounds: Vec<Option<PhpType>>, types: &[ResolvedType]) -> Option<PhpType> {
    let certain = bounds.iter().any(Option::is_none);
    let mut members: Vec<PhpType> = bounds.into_iter().flatten().collect();
    if members.is_empty() {
        return None;
    }
    if members.iter().any(PhpType::is_mixed) || (certain && types.is_empty()) {
        return Some(PhpType::mixed());
    }
    if certain {
        members.extend(types.iter().map(|rt| rt.type_string.clone()));
    }
    Some(PhpType::union(members))
}

/// What PHP guarantees about what `function` returns.
///
/// `unchecked_argument` says whether an argument's own type is only
/// documented: a built-in's return type is what the engine returns, but
/// `reset($blocks)` hands back whatever `$blocks` really holds.
fn function_return_bound(
    function: FunctionInfo,
    ctx: &ForwardWalkCtx<'_>,
    unchecked_argument: impl FnOnce() -> bool,
) -> Option<PhpType> {
    let declared = function.return_type.as_ref()?;
    if function.conditional_return.is_some() {
        return None;
    }
    let native = function.native_return_type.clone();
    let from_arguments = declared.contains_mixed()
        || declared.is_array_like()
        || declared.references_any_name(&function.template_params);
    if !from_arguments && native.as_ref() == Some(declared) {
        return None;
    }
    let is_builtin = ctx
        .file
        .backend
        .is_some_and(|backend| OutParamCallee::Function(Box::new(function)).is_builtin(backend));
    if is_builtin && !(from_arguments && unchecked_argument()) {
        return None;
    }
    if !is_builtin && native.as_ref().is_some_and(|native| !native.is_mixed()) {
        return native;
    }
    Some(native.unwrap_or_else(PhpType::mixed))
}

/// What PHP guarantees about what calling the method `selector` names on
/// one of `classes` returns, when the call resolved to `types`.
fn method_call_bound(
    selector: &ClassLikeMemberSelector<'_>,
    classes: &[Arc<ClassInfo>],
    through_class: bool,
    types: &[ResolvedType],
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    let ClassLikeMemberSelector::Identifier(ident) = selector else {
        return None;
    };
    let name = bytes_to_str(ident.value);
    let bounds = classes
        .iter()
        .map(|class| method_return_bound(class, name, through_class, scope, ctx))
        .collect();
    join_bounds(bounds, types)
}

/// What PHP guarantees about what `method_name` returns on `class`.
///
/// A method the class only answers through `__call()` is described by a
/// docblock or a framework, never by PHP.  One whose return type nothing
/// declares was read from its body, and a conditional return type was
/// decided by the call, so neither is a claim a check can catch out.
fn method_return_bound(
    class: &ClassInfo,
    method_name: &str,
    through_class: bool,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    let owner = ctx.method_owner(class, method_name, through_class, Some(scope));
    let Some(method) = owner.get_method_ci(method_name) else {
        return Some(PhpType::mixed());
    };
    let declared = method.return_type.as_ref()?;
    if method.conditional_return().is_some() {
        return None;
    }
    match &method.native_return_type {
        Some(native) if native == declared => None,
        Some(native) => Some(in_class(native, &owner)),
        // The engine keeps the word its stubs give, except for what a
        // template stands for (`ArrayIterator<int, Foo>::current()`).
        None => {
            let certain = owner.template_params.is_empty()
                && ctx.file.backend.is_some_and(|backend| {
                    OutParamCallee::Method(owner.clone(), atom(method_name)).is_builtin(backend)
                });
            (!certain).then(PhpType::mixed)
        }
    }
}

/// What PHP guarantees about what the property `name` holds on `class`.
fn property_bound(
    class: &ClassInfo,
    name: &str,
    is_static: bool,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    let declared = crate::inheritance::with_read_property(
        class,
        crate::inheritance::AccessedMember::property(name, is_static),
        name,
        &ctx.calling_scope(Some(scope)),
        ctx.file.class_loader,
        |property, owner| match (&property.native_type_hint, &property.type_hint) {
            (Some(native), Some(declared)) if native == declared => None,
            (Some(native), _) => Some(in_class(native, owner)),
            (None, _) => {
                let certain = !property.is_virtual
                    && ctx.file.backend.is_some_and(|backend| {
                        let declaring = crate::hover::find_declaring_class(
                            owner,
                            name,
                            &crate::hover::MemberKindForOrigin::Property,
                            ctx.file.class_loader,
                        );
                        crate::stubs::is_builtin_class(backend, &declaring.fqn())
                    });
                (!certain).then(PhpType::mixed)
            }
        },
    );
    // A property nothing declares is one `__get()` answers.
    declared.unwrap_or_else(|| Some(PhpType::mixed()))
}

/// `native`, a hint declared in `class`, with `self` and its like named.
fn in_class(native: &PhpType, class: &ClassInfo) -> PhpType {
    if native.contains_self_ref() {
        native.resolve_self_refs(
            &class.fqn(),
            class.parent_class.as_ref().map(|parent| parent.as_str()),
        )
    } else {
        native.clone()
    }
}

/// What a check leaves of the value `var_name` holds once the type a
/// docblock declares for it is set aside, where the check contradicts that
/// type.
///
/// `narrow` applies the check.  `None` when PHP itself rules the outcome
/// out: the type is a native one, or the native one allows nothing either.
pub(crate) fn native_left_by(
    var_name: &str,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    narrow: impl FnOnce(&mut Vec<ResolvedType>),
) -> Option<Vec<ResolvedType>> {
    let native = scope.native_bound(var_name)?;
    let mut left = ctx.resolved_types_for(native.clone());
    if left.is_empty() {
        left.push(ResolvedType::from_type_string(native.clone()));
    }
    narrow(&mut left);
    (!left.is_empty()).then_some(left)
}

/// Apply a check to what PHP guarantees about `var_name`, beside the type
/// the check narrows, so a later check that contradicts this one still
/// proves its path dead.
///
/// Returns what [`native_left_by`] says the check leaves.
pub(crate) fn narrow_native_bound(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    narrow: impl FnOnce(&mut Vec<ResolvedType>),
) -> Option<Vec<ResolvedType>> {
    let left = native_left_by(var_name, scope, ctx, narrow)?;
    scope.set_native_bound(var_name, ResolvedType::types_joined(&left));
    Some(left)
}

/// [`narrow_native_bound`] for a check that found `var_name` to be exactly
/// `value`.
pub(super) fn pin_native_bound(var_name: &str, scope: &mut ScopeState, value: &PhpType) {
    if scope
        .native_bound(var_name)
        .is_some_and(|native| value.is_subtype_of(native))
    {
        scope.set_native_bound(var_name, value.clone());
    }
}

/// Whether the value `var_name` holds can be an instance of one of
/// `classes` once the type a docblock declares for it is set aside.
///
/// A type only a docblock declares can be wrong, and a check that
/// contradicts it is how the code guards against that: the value that
/// passes is the checked class.  Only what PHP itself enforces proves the
/// path cannot run.
pub(crate) fn native_admits_instance_of<'c>(
    var_name: &str,
    classes: impl Iterator<Item = &'c ClassInfo> + std::clone::Clone,
    exact: bool,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    scope.native_bound(var_name).is_some_and(|native| {
        let native = ctx.resolved_types_for(native.clone());
        native.is_empty()
            || !condition_facts::instance_check_rules_out_all(
                &native,
                classes,
                exact,
                ctx.file.class_loader,
            )
    })
}
