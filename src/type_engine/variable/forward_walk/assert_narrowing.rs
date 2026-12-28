//! Narrowing that a call proves for the code after it: `assert()` and the
//! guard functions that work like it (`abort_unless()`, `throw_if()`, …),
//! `@phpstan-assert` and PHPUnit's assertions, a conditional return type's
//! `never` branch, and `@phpstan-self-out` re-binding the receiver.

use super::*;

use std::borrow::Cow;

use mago_span::HasSpan;
use mago_syntax::cst::argument::Argument;

use crate::atom::{atom, bytes_to_str};
use crate::php_type::PhpType;
use crate::type_engine::type_ops::condition_facts;
use crate::types::ResolvedType;

/// The guard functions whose first argument is a condition the call
/// leaves proven, paired with that parameter's name and with whether the
/// condition still holds once the call returns.
///
/// `assert()` proves its argument true outright.  Laravel's
/// `abort_unless()` / `throw_unless()` prove it true by bailing out when
/// it is false, and `abort_if()` / `throw_if()` prove its *negation* the
/// same way.  Neither the framework nor any stub annotates these four
/// with `@phpstan-assert`, so the name is the only signal there is, and
/// this is the set the Laravel PHPStan extensions special-case too.
const CONDITION_GUARD_FUNCTIONS: [(&str, &str, bool); 5] = [
    ("assert", "assertion", true),
    ("abort_if", "boolean", false),
    ("abort_unless", "boolean", true),
    ("throw_if", "condition", false),
    ("throw_unless", "condition", true),
];

/// The condition a [guard call](CONDITION_GUARD_FUNCTIONS) proves and
/// whether it holds after the call, or `None` when `expr` is not one.
///
/// Matches every spelling PHP accepts: unqualified, fully-qualified
/// (`\assert`), and any letter case.
fn guard_call_condition<'b>(expr: &'b Expression<'b>) -> Option<(&'b Expression<'b>, bool)> {
    let Expression::Call(Call::Function(fc)) = crate::parser::unwrap_parens(expr) else {
        return None;
    };
    let Expression::Identifier(ident) = fc.function else {
        return None;
    };
    let raw = bytes_to_str(ident.value());
    let called = raw.strip_prefix('\\').unwrap_or(raw);
    let (_, param, holds_after) = CONDITION_GUARD_FUNCTIONS
        .iter()
        .find(|(name, _, _)| called.eq_ignore_ascii_case(name))?;

    // A named argument may sit anywhere in the list, so `abort_if(code:
    // 404, boolean: $x === null)` still has to reach the condition.
    let condition = match fc.argument_list.arguments.first()? {
        Argument::Positional(pos) => pos.value,
        Argument::Named(_) => fc
            .argument_list
            .arguments
            .iter()
            .find_map(|arg| match arg {
                Argument::Named(named)
                    if bytes_to_str(named.name.value).eq_ignore_ascii_case(param) =>
                {
                    Some(named.value)
                }
                _ => None,
            })?,
    };
    Some((condition, *holds_after))
}

/// Process assert narrowing (assert($x instanceof Foo), @phpstan-assert, etc.)
pub(crate) fn process_assert_narrowing<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // Every narrowing path below only fires for a (possibly parenthesized)
    // call expression, so a non-call statement can never be an assert() /
    // custom type-guard call. Bail out before the scope clone below, which
    // otherwise runs once per in-scope variable for every statement.
    let unwrapped = match expr {
        Expression::Parenthesized(inner) => inner.expression,
        other => other,
    };
    if !matches!(unwrapped, Expression::Call(_)) {
        return;
    }

    // Each class of a union receiver promises only what its own method
    // says, so each is narrowed on its own and the outcomes are joined.
    if let Expression::Call(Call::Method(call)) = unwrapped
        && let ClassLikeMemberSelector::Identifier(ident) = &call.method
        && let Some(receiver) = condition_facts::expr_to_subject_key(call.object)
    {
        let receiver_types = scope.get(&receiver).to_vec();
        let method_name = bytes_to_str(ident.value);
        // What each class asserts, `None` for an entry with no class.  A
        // tag about the receiver itself narrows the union as a whole, so
        // only promises about members and arguments are split.
        let assertions = |rt: &ResolvedType| {
            rt.class_info.as_ref().map(|cls| {
                condition_facts::find_assertion_method_in_chain(
                    cls,
                    method_name,
                    ctx.file.class_loader,
                    &mut Vec::new(),
                    0,
                )
                .map(|(method, _)| method.type_assertions().to_vec())
                .unwrap_or_default()
            })
        };
        let per_class: Vec<_> = if receiver_types.len() > 1 {
            receiver_types.iter().filter_map(assertions).collect()
        } else {
            Vec::new()
        };
        if per_class.iter().any(|tags| !tags.is_empty())
            && !per_class
                .iter()
                .flatten()
                .any(|tag| tag.param_name == "$this")
            && let Some(joined) =
                narrow_per_receiver_class(&receiver, &receiver_types, scope, |branch| {
                    process_assert_narrowing(expr, branch, ctx)
                })
        {
            *scope = joined;
            return;
        }
    }

    let guard = guard_call_condition(expr);

    // ── Handle assert($x instanceof Foo) for variables NOT yet in scope ──
    // When a foreach binds a variable but the iterable element type is
    // unknown, the variable won't be in the scope map.  A subsequent
    // `assert($x instanceof Foo)` (or `abort_unless($x instanceof Foo,
    // 403)`) should add it with the asserted type.
    if let Some((condition, true)) = guard
        && let Expression::Binary(bin) = condition
        && bin.operator.is_instanceof()
        && let Expression::Variable(Variable::Direct(dv)) = bin.lhs
    {
        let var_name = bytes_to_str(dv.name).to_string();
        if scope.get(&var_name).is_empty() {
            // Variable not in scope — seed it with the asserted type.
            if let Some(name) = ctx.written_names().static_receiver_class_name(bin.rhs) {
                let resolved = crate::type_engine::type_resolution::type_hint_to_classes_typed(
                    &PhpType::named(atom(&name)),
                    &ctx.current_class.fqn(),
                    ctx.file.all_classes,
                    ctx.file.class_loader,
                );
                if !resolved.is_empty() {
                    scope.set(
                        &var_name,
                        ResolvedType::from_classes_with_hint(resolved, PhpType::named(atom(&name))),
                    );
                } else {
                    scope.set(
                        &var_name,
                        vec![ResolvedType::from_type_string(PhpType::named(atom(&name)))],
                    );
                }
            }
        }
    }

    // Seed property/array-access subject keys that appear as arguments
    // to the assert call (e.g. `assertInstanceOf(X::class, $view->component)`
    // or a `@phpstan-assert` helper called on `$arg->value`) so the
    // narrowing loop below can find and narrow them.
    let has_assertions = seed_assert_arg_subject_keys(expr, scope, ctx);

    // Re-export narrowing: PHPUnit's `assertTrue()` / `assertFalse()` carry
    // `@psalm-assert true/false $condition`.  When the argument is a boolean
    // condition expression (e.g. `property_exists($x, 'p')`), proving it
    // true/false is equivalent to a guard on that condition, so run the
    // standard condition-narrowing pipeline on the argument.
    let reexport_conditions = if has_assertions {
        let reexport_snapshot = scope.locals.clone();
        let reexport_resolver = |vn: &str| -> Vec<ResolvedType> {
            reexport_snapshot.get_named(vn).cloned().unwrap_or_default()
        };
        let reexport_ctx = build_var_ctx("", ctx, &reexport_resolver);
        condition_facts::collect_assert_reexport_conditions(expr, &reexport_ctx)
    } else {
        Vec::new()
    };
    for (condition, asserts_true) in reexport_conditions {
        if asserts_true {
            apply_condition_narrowing(condition, scope, ctx);
        } else {
            apply_condition_narrowing_inverse(condition, scope, ctx);
        }
    }

    // A conditional return type whose `never` branch some argument value
    // would have selected proves that value never reached the call.
    apply_never_branch_narrowing(unwrapped, scope, ctx);

    // `assert(<condition>)` proves its argument true for everything that
    // follows in the same scope, exactly the way entering `if (<condition>)`
    // proves it for the block body.  `abort_if(<condition>, 404)` and its
    // siblings prove the same thing about the branch that survives them,
    // just in the polarity their name picks.  Feeding the argument into the
    // same pipeline the `if` takes means every guard form is honoured in
    // both places: `$x !== null`, `$x !== false`, `is_string($x)`, `&&`
    // chains, and so on.
    if let Some((condition, holds_after)) = guard {
        if holds_after {
            apply_condition_narrowing(condition, scope, ctx);
        } else {
            apply_condition_narrowing_inverse(condition, scope, ctx);
        }
    }

    // PHPUnit's `assertSame()`, `assertCount()`, `assertArrayHasKey()` and
    // `assertNotEmpty()` (and their negations) prove the `===`, `count()`,
    // `array_key_exists()` and `!empty()` checks they stand for, so those
    // are narrowed as if they were written out in an `assert()`.
    if let Expression::Call(call) = unwrapped {
        let phpunit_assertion = {
            let snapshot = scope.locals.clone();
            let resolver = |vn: &str| -> Vec<ResolvedType> {
                snapshot.get_named(vn).cloned().unwrap_or_default()
            };
            let var_ctx = build_var_ctx("", ctx, &resolver);
            condition_facts::phpunit_assertion(call, &var_ctx)
        };
        match phpunit_assertion {
            Some(condition_facts::PhpunitAssertion::Same {
                expected,
                actual,
                identical,
            }) => {
                let span = call.span();
                let comparison = Expression::Binary(Binary {
                    lhs: expected,
                    operator: if identical {
                        BinaryOperator::Identical(span)
                    } else {
                        BinaryOperator::NotIdentical(span)
                    },
                    rhs: actual,
                });
                apply_condition_narrowing(&comparison, scope, ctx);
            }
            Some(condition_facts::PhpunitAssertion::Count {
                expected,
                haystack,
                equal,
            }) => apply_count_assertion(haystack, expected, equal, scope, ctx),
            Some(condition_facts::PhpunitAssertion::HasKey {
                key,
                array,
                present,
            }) => apply_array_key_assertion(key, array, present, scope, ctx),
            Some(condition_facts::PhpunitAssertion::Truthy { actual, empty }) => {
                if empty {
                    apply_condition_narrowing_inverse(actual, scope, ctx);
                } else {
                    apply_condition_narrowing(actual, scope, ctx);
                }
            }
            None => {}
        }
    }

    // Apply assert narrowing to each variable the call names.
    let scope_resolver = scope.snapshot_resolver();
    // Most calls assert nothing, which is worth finding out once rather than
    // for each variable.  Asked again because the narrowing above can have
    // changed what the receiver is.
    if !has_assertions
        && let Expression::Call(call) = unwrapped
        && condition_facts::extract_call_assertions(call, &build_var_ctx("", ctx, &scope_resolver))
            .is_none()
    {
        return;
    }
    let var_names = scope_keys_named_by(expr, scope);
    for var_name in var_names {
        let var_ctx = ctx.var_ctx_for_with_scope(
            &var_name,
            ctx.cursor_offset,
            &scope_resolver,
            Some(scope.proofs()),
        );
        let before = scope.get(&var_name).to_vec();
        let mut results = before.clone();

        // @phpstan-assert / @psalm-assert
        let mut outcome = condition_facts::CustomAssertOutcome::default();
        ResolvedType::apply_narrowing(&mut results, |classes| {
            condition_facts::try_apply_custom_assert_narrowing(
                expr,
                &var_ctx,
                classes,
                &mut outcome,
            )
        });
        let condition_facts::CustomAssertOutcome {
            type_guard,
            asserted_value,
            asserted_whole,
            intersected,
            asserted_classes,
        } = outcome;
        // An asserted class no alternative of the subject can be an
        // instance of proves the call never returns, unless only a docblock
        // declares the subject: then the assertion found it wrong.
        let contradicting = asserted_classes.iter().find_map(|asserted| {
            let checked = condition_facts::resolve_narrowing_target(asserted, &var_ctx);
            (checked.len() == asserted.union_members().len()
                && condition_facts::instance_check_rules_out_all(
                    &before,
                    checked.iter().map(|c| &**c),
                    false,
                    ctx.file.class_loader,
                ))
            .then_some(checked)
        });
        if let Some(checked) = contradicting {
            if native_admits_instance_of(&var_name, checked.iter().map(|c| &**c), false, scope, ctx)
            {
                scope.set(
                    &var_name,
                    checked.into_iter().map(ResolvedType::from_arc).collect(),
                );
                correct_entry_in_shapes(&var_name, scope, ctx);
            } else {
                mark_exhausted(&var_name, scope);
            }
            continue;
        }
        // The assertion proved a class the subject does not nominally
        // implement, so the entries describe one value that is all of them
        // rather than a choice between them.  Untagged they join as a
        // union, which satisfies neither half's declared type.
        if intersected {
            ResolvedType::tag_as_intersection(&mut results);
        }

        // A scalar / pseudo-type assertion (`assertIsString`, `assertIsObject`,
        // `assertIsArray`, their `assertIsNot*` negations, or the `object`
        // fallback for an unresolvable `assertInstanceOf` class argument) is a
        // type guard, not a class narrowing.  Apply it on the full resolved
        // types so union members are kept or dropped by category — e.g.
        // `assertIsObject` drops null/scalar members while keeping the class,
        // and `assertIsNotObject` drops the class.
        // Only a check that names no class proves nothing survived it; a
        // class narrowing comes back empty when the class does not load.
        let mut exhaustible = false;
        // Nothing known about the subject (an untyped parameter) is any
        // value at all, which a positive guard or whole assertion narrows
        // the way it narrows `mixed`.
        let asserts_positively = matches!(type_guard, Some((_, false)))
            || asserted_whole.iter().any(|(_, exclude)| !exclude);
        // An exclusion rules a type out of that same any value, which is
        // kept only when it did.
        let asserts_not_null = condition_facts::call_asserts_not_null(expr, &var_ctx);
        let excludes = matches!(type_guard, Some((_, true)))
            || asserted_whole.iter().any(|(_, exclude)| *exclude)
            || asserts_not_null;
        let untyped = before.is_empty() && results.is_empty() && scope.contains(&var_name);
        if before.is_empty() && results.is_empty() && (asserts_positively || untyped && excludes) {
            results.push(ResolvedType::from_type_string(PhpType::mixed()));
        }
        if let Some((kind, exclude)) = type_guard {
            exhaustible = true;
            if exclude {
                condition_facts::apply_type_guard_exclusion(
                    kind,
                    &mut results,
                    Some(ctx.file.class_loader),
                );
            } else {
                condition_facts::apply_type_guard_inclusion(
                    kind,
                    &mut results,
                    Some(ctx.file.class_loader),
                );
            }
        }
        if let Some(value) = &asserted_value {
            condition_facts::narrow_to_asserted_value(value, &mut results);
        }
        for (asserted, exclude) in &asserted_whole {
            exhaustible |= narrow_to_assertion(
                &var_name,
                &mut results,
                asserted,
                *exclude,
                ctx,
                &scope_resolver,
            );
        }

        // A not-null assertion (`@phpstan-assert !null $x`, e.g. PHPUnit's
        // `assertNotNull`) removes the `null` pseudo-type, which the
        // class-based exclusion above cannot express.  Strip null from the
        // subject's resolved types directly so a value that was tracked as
        // exactly `null` (e.g. after `$obj->prop = null;`) no longer reads
        // as null after the assertion.
        if asserts_not_null {
            strip_null_from_types(&mut results);
        }
        let excludes_null = asserts_not_null
            || matches!(
                type_guard,
                Some((condition_facts::TypeGuardKind::Null, true))
            )
            || asserted_whole
                .iter()
                .any(|(asserted, exclude)| *exclude && asserted.accepts_null());
        let native = (asserts_positively || excludes)
            .then(|| {
                narrow_native_bound(&var_name, scope, ctx, |native| {
                    if let Some((kind, exclude)) = type_guard {
                        let loader = Some(ctx.file.class_loader);
                        if exclude {
                            condition_facts::apply_type_guard_exclusion(kind, native, loader);
                        } else {
                            condition_facts::apply_type_guard_inclusion(kind, native, loader);
                        }
                    }
                    for (asserted, exclude) in &asserted_whole {
                        narrow_to_assertion(
                            &var_name,
                            native,
                            asserted,
                            *exclude,
                            ctx,
                            &scope_resolver,
                        );
                    }
                    if asserts_not_null {
                        strip_null_from_types(native);
                    }
                })
            })
            .flatten();
        if before.is_empty()
            && !asserts_positively
            && results.len() == 1
            && results[0].type_string == PhpType::mixed()
        {
            results.clear();
        }

        if resolved_types_differ(&results, &before) {
            if results.is_empty() && exhaustible && !before.is_empty() {
                // A failed exclusion says only that the docblock is wrong,
                // while a positive assertion, or one that rules out `null`,
                // says what the value is instead.
                match native {
                    Some(native) if excludes_null || asserts_positively && !excludes => {
                        contradict_docblock(&var_name, native, scope, ctx);
                    }
                    _ => mark_exhausted(&var_name, scope),
                }
            } else if results.is_empty() {
                // Narrowing removed all types (e.g. assert($x instanceof
                // UnresolvableClass)).  Explicitly clear the variable so
                // that diagnostics see "unknown type" and suppress false
                // positives.  `scope.set()` is a no-op for empty vecs.
                scope.set_untyped(&var_name);
            } else {
                scope.set(&var_name, results);
                super::cond_narrowing::write_offset_into_enclosing_shapes(&var_name, scope, ctx);
            }
        }
    }
}

/// Remove `null` from every type in `types`, dropping the ones that are
/// nothing else.
fn strip_null_from_types(types: &mut Vec<ResolvedType>) {
    types.retain_mut(|rt| match rt.type_string.non_null_type() {
        Some(non_null) => {
            rt.type_string = non_null;
            true
        }
        None => {
            if let Some(left) = rt.type_string.mixed_without(&PhpType::null()) {
                rt.type_string = left;
            }
            rt.type_string != PhpType::null()
        }
    });
}

/// `@psalm-this-out` / `@phpstan-self-out`: a call to a method carrying
/// this annotation changes the type the walker tracks for its receiver,
/// the way an assignment changes a variable's type.  Method-level
/// template parameters bound from the call's arguments are substituted
/// into the annotation's type before it replaces the receiver's tracked
/// type: `$box->replace('x')` on a `MutableBox<int> $box`, where
/// `replace(U $value)` declares `@psalm-this-out self<U>`, re-binds
/// `$box` to `MutableBox<string>` for whatever runs after the call, in
/// the same expression or after it.
///
/// Only fires for a receiver that is a plain variable already in scope
/// with a resolved class, a property path (see
/// [`self_out_receiver_key`]), or `$this` through `parent::`, `self::` or
/// `static::`.  A `?->` call that found its receiver null changed nothing,
/// so a receiver that may be null still may be.  The self-out type replaces the receiver's, except that on
/// the enclosing class's own `$this` a self-out naming `static` or `$this`
/// is still the instance the method runs on, so its late-bound type stays
/// beside the new one (see [`this_after_self_out`]).
///
/// [`this_after_self_out`]: crate::type_engine::variable::resolution::this_after_self_out
pub(crate) fn process_self_out_narrowing<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // `parent::m()`, `self::m()` and `static::m()` act on `$this`.
    let (receiver, method, argument_list) = match expr {
        Expression::Call(Call::Method(mc)) => (Some(mc.object), &mc.method, &mc.argument_list),
        Expression::Call(Call::NullSafeMethod(mc)) => {
            (Some(mc.object), &mc.method, &mc.argument_list)
        }
        Expression::Call(Call::StaticMethod(sc))
            if matches!(
                sc.class,
                Expression::Parent(_) | Expression::Self_(_) | Expression::Static(_)
            ) =>
        {
            (None, &sc.method, &sc.argument_list)
        }
        _ => return,
    };
    let nullsafe = matches!(expr, Expression::Call(Call::NullSafeMethod(_)));
    let via_parent = matches!(
        expr,
        Expression::Call(Call::StaticMethod(sc)) if matches!(sc.class, Expression::Parent(_))
    );
    let ClassLikeMemberSelector::Identifier(ident) = method else {
        return;
    };
    let key = match receiver {
        Some(object) => match self_out_receiver_key(object) {
            Some(key) => key,
            None => return,
        },
        None => Cow::Borrowed("$this"),
    };
    let var_name: &str = &key;
    // A trait's `$this` is whichever class uses it, which has no single
    // late-bound type to keep beside the new one.
    let this_class = (var_name == "$this").then_some(ctx.current_class);
    if this_class.is_some_and(|class| {
        scope.rebound_this
            || class.name.is_empty()
            || class.kind == crate::types::ClassLikeKind::Trait
    }) {
        return;
    }
    let method_name = bytes_to_str(ident.value).to_string();

    let mut before = scope.get(var_name).to_vec();
    if before.is_empty() && condition_facts::is_member_path_key(var_name) {
        before = super::cond_narrowing::declared_key_type(var_name, scope, ctx);
    }
    if before.is_empty() {
        return;
    }
    // `$this` starts out as the enclosing class as declared, without the
    // members it inherits, one of which may be the method called.
    if let Some(class) = this_class
        && class.get_method_ci(&method_name).is_none()
    {
        for rt in &mut before {
            if let Some(ci) = &rt.class_info
                && ci.get_method_ci(&method_name).is_none()
            {
                rt.class_info = Some(crate::virtual_members::resolve_class_fully_maybe_cached(
                    ci,
                    ctx.file.class_loader,
                    ctx.resolved_class_cache,
                ));
            }
        }
    }
    // `parent::m()` runs the parent's `m`, not an override the receiver has.
    let parent_owner = if via_parent {
        let Some(parent) = ctx
            .current_class
            .parent_class
            .and_then(|name| (ctx.file.class_loader)(crate::Fqn::new(&name)))
        else {
            return;
        };
        Some(crate::virtual_members::resolve_class_fully_maybe_cached(
            &parent,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        ))
    } else {
        None
    };
    fn owner_of<'a>(
        parent_owner: &'a Option<std::sync::Arc<crate::types::ClassInfo>>,
        rt: &'a ResolvedType,
    ) -> Option<&'a std::sync::Arc<crate::types::ClassInfo>> {
        parent_owner.as_ref().or(rt.class_info.as_ref())
    }
    // Cheap check before the template substitution machinery below runs:
    // bail out unless at least one branch's class actually declares a
    // self-out type for this method.
    if !before.iter().any(|rt| {
        owner_of(&parent_owner, rt)
            .and_then(|c| c.get_method_ci(&method_name))
            .is_some_and(|m| m.self_out().is_some())
    }) {
        return;
    }

    let arg_texts = crate::type_engine::variable::raw_type_inference::extract_arg_texts_from_ast(
        argument_list,
        ctx.file.content,
    );
    let arg_refs: Vec<&str> = arg_texts.iter().map(|s| s.as_str()).collect();
    let text_args = arg_texts.join(", ");

    let scope_resolver = scope.snapshot_resolver();
    let var_ctx = ctx.var_ctx_for_with_scope(
        var_name,
        ctx.cursor_offset,
        &scope_resolver,
        Some(scope.proofs()),
    );
    let rctx = var_ctx.as_resolution_ctx();

    let mut changed = false;
    let mut results: Vec<ResolvedType> = Vec::with_capacity(before.len());
    for rt in &before {
        let mutated = owner_of(&parent_owner, rt).and_then(|owner| {
            let method = owner.get_method_ci(&method_name)?;
            // `$obj->m()` on a static method runs on no object, so whatever
            // its `@phpstan-self-out` says leaves `$obj` as it was.
            if method.is_static && receiver.is_some() {
                return None;
            }
            method.self_out()?;
            let mut template_subs = crate::type_engine::call_resolution::build_call_template_subs(
                owner,
                &method_name,
                &arg_refs,
                Some(&rt.type_string),
                None,
                &rctx,
            );
            // `$this`'s templates are the ones the instance at hand was
            // created with, known only by their bounds.
            if let Some(class) = this_class {
                for (name, marker) in
                    crate::type_engine::variable::resolution::class_template_markers(class)
                {
                    template_subs.entry(name).or_insert(marker);
                }
            }
            // Values that name the owner's own templates go into the
            // declaration, which does not hold them yet.
            let declared;
            let method = if crate::type_engine::call_resolution::template_values_name_own_templates(
                owner,
                &template_subs,
            ) {
                declared = crate::virtual_members::resolve_class_fully_maybe_cached(
                    owner,
                    ctx.file.class_loader,
                    rctx.resolved_class_cache,
                );
                declared
                    .get_method_ci(&method_name)
                    .filter(|m| m.self_out().is_some())
                    .unwrap_or(method)
            } else {
                method
            };
            let substituted = crate::type_engine::variable::rhs_resolution::self_out_for_call(
                owner,
                method,
                &text_args,
                &template_subs,
                &var_ctx,
            )?;
            let late_bound = substituted.contains_late_bound();
            let non_null = rt.type_string.non_null_type();
            let final_ty = if substituted.contains_self_ref() {
                substituted.replace_self_with_type(non_null.as_ref().unwrap_or(&rt.type_string))
            } else {
                substituted
            };
            let final_ty = match this_class {
                Some(class) if late_bound => {
                    crate::type_engine::variable::resolution::this_after_self_out(class, final_ty)
                }
                _ => final_ty,
            };
            // Re-resolve the class for the new type rather than keeping the
            // receiver's existing `class_info`: that one still carries the
            // *old* template substitution, so members typed by a template
            // parameter would keep resolving to the pre-call binding.
            let classes = crate::type_engine::type_resolution::type_hint_to_classes_typed(
                &final_ty,
                &ctx.current_class.fqn(),
                ctx.file.all_classes,
                ctx.file.class_loader,
            );
            let mut types = if classes.is_empty() {
                vec![ResolvedType::from_type_string(final_ty)]
            } else {
                ResolvedType::from_classes_with_hint(classes, final_ty)
            };
            if nullsafe && rt.type_string.accepts_null() {
                types.push(ResolvedType::from_type_string(PhpType::null()));
            }
            Some(types)
        });
        match mutated {
            Some(new_rts) => {
                changed = true;
                results.extend(new_rts);
            }
            None => results.push(rt.clone()),
        }
    }

    if changed {
        scope.set(var_name, results);
    }
}

/// The scope key of a receiver a self-out type can be recorded for: a
/// variable, or a chain of property reads off a variable or a static
/// property (`$h->factory`, `$h?->a?->b`, `Holder::$factory->next`).
///
/// A chain that goes through a call or an array element is left out: the
/// next read of it may well give another object.
fn self_out_receiver_key<'b>(object: &'b Expression<'b>) -> Option<Cow<'b, str>> {
    let object = crate::parser::unwrap_parens(object);
    if let Expression::Variable(Variable::Direct(dv)) = object {
        return Some(Cow::Borrowed(bytes_to_str(dv.name)));
    }
    let mut base = object;
    loop {
        match base {
            Expression::Access(Access::Property(pa)) => base = pa.object,
            Expression::Access(Access::NullSafeProperty(pa)) => base = pa.object,
            Expression::Access(Access::StaticProperty(_))
            | Expression::Variable(Variable::Direct(_)) => break,
            _ => return None,
        }
    }
    condition_facts::expr_to_subject_key(object).map(Cow::Owned)
}

/// Subtract from each argument the values a `never` branch of the callee's
/// conditional return type rules out.
///
/// `throw_unless()`, `throw_if()`, `abort_unless()` and their family carry
/// no `@phpstan-assert` tag; they declare their effect in the return type
/// itself:
///
/// ```text
/// @return ($condition is false ? never : ($condition is non-empty-mixed ? TValue : never))
/// ```
///
/// A `null` argument lands on a `never` branch there, so a run that gets
/// past the call did not pass one, and the following scope can drop it.
/// This is the same subtraction the `if (!$x) { throw …; }` form already
/// gets, derived from the declaration instead of from a body.
fn apply_never_branch_narrowing<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Expression::Call(call) = expr else {
        return;
    };

    let snapshot = scope.locals.clone();
    let resolver =
        |vn: &str| -> Vec<ResolvedType> { snapshot.get_named(vn).cloned().unwrap_or_default() };
    let var_ctx = build_var_ctx("", ctx, &resolver);
    let Some(info) = condition_facts::extract_conditional_return_call(call, &var_ctx) else {
        return;
    };

    // A subject named by an argument is keyed the same way a condition's
    // subject is, so a property path or a call argument narrows too.
    seed_assert_arg_subject_keys(expr, scope, ctx);

    for (index, parameter) in info.parameters.iter().enumerate() {
        let Some(argument) = info.argument_list.arguments.iter().nth(index) else {
            continue;
        };
        let arg_expr = condition_facts::argument_value(argument);
        let Some(key) = condition_facts::expr_to_subject_key(arg_expr) else {
            continue;
        };
        let current = scope.get(&key).to_vec();
        if current.is_empty() {
            continue;
        }
        let joined = ResolvedType::types_joined(&current);
        let ruled_out = condition_facts::never_ruled_out_members(
            &info.return_type,
            &parameter.name,
            &joined,
            ctx.file.class_loader,
        );
        if ruled_out.is_empty() {
            continue;
        }
        let kept: Vec<ResolvedType> = current
            .into_iter()
            .filter_map(|mut rt| {
                match subtract_members(&rt.type_string, &ruled_out) {
                    Subtracted::Unchanged => {}
                    Subtracted::Nothing => return None,
                    Subtracted::Left(narrowed) => rt.type_string = narrowed,
                }
                Some(rt)
            })
            .collect();
        if kept.is_empty() {
            mark_exhausted(&key, scope);
        } else {
            scope.set(&key, kept);
        }
    }
}

/// What [`subtract_members`] leaves of a type.
enum Subtracted {
    Unchanged,
    Nothing,
    Left(PhpType),
}

/// `ty` with every alternative `ruled_out` names removed.
fn subtract_members(ty: &PhpType, ruled_out: &[PhpType]) -> Subtracted {
    let members = condition_facts::split_into_runtime_members(ty);
    let kept: Vec<PhpType> = members
        .iter()
        .filter(|member| !ruled_out.iter().any(|out| out.equivalent(member)))
        .cloned()
        .collect();
    if kept.is_empty() {
        Subtracted::Nothing
    } else if kept.len() == members.len() {
        Subtracted::Unchanged
    } else {
        Subtracted::Left(PhpType::union(kept))
    }
}
