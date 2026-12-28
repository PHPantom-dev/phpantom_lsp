use super::*;
use crate::class_lookup::Fqn;
use crate::type_engine::call_resolution::TemplateCallee;

/// Apply `@phpstan-assert-if-true` / `@phpstan-assert-if-false` narrowing
/// from a function or static/instance method call used as a condition.
///
/// When `inverted` is false we are in the truthy branch (then-body or
/// while-body).  When `inverted` is true we are in the else branch or
/// applying guard-clause inverse narrowing.
pub(crate) fn apply_phpstan_assert_condition_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inverted: bool,
) {
    use crate::types::AssertionKind;

    // `$name === 'static' && $scope->isInClass()` proves both operands in
    // the truthy branch, so each one's own tags apply.  Written as one
    // expression the chain is not a call at all, and the extractors below
    // would find nothing to read.  The inverse path needs no equivalent:
    // `apply_condition_narrowing_inverse` does the De Morgan
    // decomposition and hands this function a single operand.
    if !inverted {
        let operands = collect_and_chain_operands(condition);
        if operands.len() > 1 {
            for operand in &operands {
                apply_phpstan_assert_condition_narrowing(operand, scope, ctx, inverted);
            }
            return;
        }
    }

    // Unwrap parentheses and detect negation (`!func($var)`).
    let (func_call_expr, condition_negated) = condition_facts::unwrap_condition_negation(condition);

    // `if ($ok = check($a))` tests what the call returned.
    let func_call_expr = match func_call_expr {
        Expression::Assignment(assignment) if assignment.operator.is_assign() => {
            unwrap_parens(assignment.rhs)
        }
        other => other,
    };
    // Determine whether the function returned true in this branch.
    let function_returned_true = !(inverted ^ condition_negated);

    let call = match func_call_expr {
        Expression::Call(c) => c,
        // Reading a hooked property runs its `get` hook, whose tags promise
        // what a call to an asserting method would.
        Expression::Access(access @ (Access::Property(_) | Access::NullSafeProperty(_))) => {
            let (object, property, nullsafe) = match access {
                Access::Property(fetch) => (fetch.object, &fetch.property, false),
                Access::NullSafeProperty(fetch) => (fetch.object, &fetch.property, true),
                _ => return,
            };
            let ClassLikeMemberSelector::Identifier(ident) = property else {
                return;
            };
            if nullsafe && !function_returned_true {
                return;
            }
            let scope_resolver = scope.snapshot_resolver();
            let mut to_apply = Vec::new();
            collect_receiver_member_assertions(
                object,
                ReceiverMember::Property {
                    name: bytes_to_str(ident.value),
                },
                function_returned_true,
                scope,
                ctx,
                &scope_resolver,
                &mut to_apply,
            );
            apply_collected_assertions(to_apply, scope, ctx, &scope_resolver);
            return;
        }
        _ => return,
    };

    let scope_resolver = scope.snapshot_resolver();

    // Every conclusion is gathered before any is applied: the asserted
    // type, whether it is ruled out, and the scope key it is about.
    let mut to_apply: Vec<(crate::php_type::PhpType, bool, String)> = Vec::new();
    match call {
        Call::Function(func_call) => 'function: {
            if function_returned_true && let Some(found) = substring_check_subject(func_call) {
                to_apply.push(found);
            }
            let Some(func_info) = condition_facts::called_function(
                func_call,
                &build_var_ctx("", ctx, &scope_resolver),
            ) else {
                break 'function;
            };
            if func_info.type_assertions.is_empty() {
                break 'function;
            }
            let assertions =
                merge_negated_exclusions(&func_info.type_assertions, function_returned_true);
            let skip_negations = negations_are_disjunctive(&assertions, function_returned_true);
            for assertion in assertions.iter() {
                let applies_positively = match assertion.kind {
                    AssertionKind::IfTrue => function_returned_true,
                    AssertionKind::IfFalse => !function_returned_true,
                    AssertionKind::Always => continue,
                };
                // The branch this tag does not name is reached by negating
                // what it promises, which only holds for the subtype form:
                // `-if-true Foo` failing means the value was not a `Foo`.
                // The equality form promises a comparison instead, and a
                // failed comparison rules nothing out, so it stays a one-way
                // implication.  Laravel's `filled()` carries
                // `@phpstan-assert-if-false !=numeric|bool`, and inverting
                // that made every filled value look like `numeric|bool`.
                if !applies_positively && (assertion.is_equality || skip_negations) {
                    continue;
                }
                let mut arg_vars = condition_facts::find_assertion_arg_variables(
                    &func_call.argument_list,
                    &assertion.param_name,
                    &func_info.parameters,
                );
                let fallback = if arg_vars.is_empty() {
                    condition_facts::null_fallback_assertion_arg(
                        &func_call.argument_list,
                        &assertion.param_name,
                        &func_info.parameters,
                    )
                } else {
                    None
                };
                if arg_vars.is_empty() && fallback.is_none() {
                    continue;
                }
                let should_exclude = assertion.negated ^ !applies_positively;
                let asserted_type = condition_facts::bind_call_templates(
                    &assertion.asserted_type,
                    &func_info.template_params,
                    &TemplateCallee::of_function(&func_info),
                    &func_call.argument_list,
                    &build_var_ctx("", ctx, &scope_resolver),
                );
                arg_vars.extend(fallback.filter(|_| {
                    condition_facts::assertion_rules_out_null(&asserted_type, should_exclude)
                }));
                for arg_var in arg_vars {
                    to_apply.push((asserted_type.clone(), should_exclude, arg_var));
                }
            }
        }
        Call::StaticMethod(static_call) => {
            let method_name = match &static_call.method {
                ClassLikeMemberSelector::Identifier(ident) => bytes_to_str(ident.value).to_string(),
                _ => return,
            };
            // Resolve the receiver to a class, handling `self`, `static`,
            // `parent`, and subclass names.
            let Some(class_info) = ctx.written_names().static_receiver_class(static_call.class)
            else {
                return;
            };
            // Search the trait/parent chain so assertions declared on an
            // ancestor (e.g. PHPUnit's `Assert`) are found.  Uses raw class
            // loads only, avoiding a full merge that would poison the shared
            // resolved-class cache mid-walk.
            let (method, _) = match condition_facts::find_assertion_method_in_chain(
                &class_info,
                &method_name,
                ctx.file.class_loader,
                &mut Vec::new(),
                0,
            ) {
                Some(found) => found,
                None => return,
            };
            let assertions =
                merge_negated_exclusions(method.type_assertions(), function_returned_true);
            let skip_negations = negations_are_disjunctive(&assertions, function_returned_true);
            for assertion in assertions.iter() {
                let applies_positively = match assertion.kind {
                    AssertionKind::IfTrue => function_returned_true,
                    AssertionKind::IfFalse => !function_returned_true,
                    AssertionKind::Always => continue,
                };
                if !applies_positively && (assertion.is_equality || skip_negations) {
                    continue;
                }
                let mut arg_vars = condition_facts::find_assertion_arg_variables(
                    &static_call.argument_list,
                    &assertion.param_name,
                    &method.parameters,
                );
                let fallback = if arg_vars.is_empty() {
                    condition_facts::null_fallback_assertion_arg(
                        &static_call.argument_list,
                        &assertion.param_name,
                        &method.parameters,
                    )
                } else {
                    None
                };
                if arg_vars.is_empty() && fallback.is_none() {
                    continue;
                }
                let should_exclude = assertion.negated ^ !applies_positively;
                if should_exclude
                    && assertion.asserted_type.contains_late_bound()
                    && !condition_facts::static_call_names_called_class(
                        static_call.class,
                        &class_info,
                    )
                {
                    continue;
                }
                let asserted_type = condition_facts::bind_call_templates(
                    &assertion.asserted_type,
                    method.template_params(),
                    &TemplateCallee::of_method(&method),
                    &static_call.argument_list,
                    &build_var_ctx("", ctx, &scope_resolver),
                );
                arg_vars.extend(fallback.filter(|_| {
                    condition_facts::assertion_rules_out_null(&asserted_type, should_exclude)
                }));
                // Resolve `self`/`static`/`$this` in the asserted type
                // against the declaring class, not the enclosing class.
                let resolved_assert_type = if asserted_type.contains_self_ref() {
                    asserted_type.replace_self(&class_info.fqn())
                } else {
                    asserted_type
                };
                for arg_var in arg_vars {
                    to_apply.push((resolved_assert_type.clone(), should_exclude, arg_var));
                }
            }
        }
        Call::Method(MethodCall {
            object,
            method,
            argument_list,
            ..
        })
        | Call::NullSafeMethod(NullSafeMethodCall {
            object,
            method,
            argument_list,
            ..
        }) => {
            let ClassLikeMemberSelector::Identifier(ident) = method else {
                return;
            };
            // `$var?->method()` returns `null` for a `null` receiver, so
            // only the outcome where it returned `true` is the method's.
            if matches!(call, Call::NullSafeMethod(_)) && !function_returned_true {
                return;
            }
            collect_receiver_member_assertions(
                object,
                ReceiverMember::Method {
                    name: bytes_to_str(ident.value),
                    argument_list,
                },
                function_returned_true,
                scope,
                ctx,
                &scope_resolver,
                &mut to_apply,
            );
        }
    }

    // What a subject is goes in before what it is not, the way PHPStan
    // applies a subject's sure types before its sure-not types.  Where
    // `-if-true string[]` failed beside `-if-false int[]`, `string[]` is
    // then ruled out of the `array<int>` the inclusion left, which shares
    // only `[]` with it.  Ruled out of the wider `array<mixed>` first, it
    // would have left a non-empty array for `int[]` to narrow.
    apply_collected_assertions(to_apply, scope, ctx, &scope_resolver);
}

/// Apply what a condition's tags concluded, each to the scope key it is
/// about.
fn apply_collected_assertions(
    mut to_apply: Vec<(crate::php_type::PhpType, bool, String)>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    scope_resolver: &dyn Fn(&str) -> Vec<ResolvedType>,
) {
    to_apply.sort_by_key(|(_, should_exclude, _)| *should_exclude);
    for (asserted_type, should_exclude, target_var) in to_apply {
        apply_assertion_to_key(
            &target_var,
            &asserted_type,
            should_exclude,
            scope,
            ctx,
            scope_resolver,
        );
    }
}

/// The member of a receiver whose tags a condition reads: a method it calls,
/// or a property whose `get` hook it runs by reading it.
enum ReceiverMember<'b> {
    Method {
        name: &'b str,
        argument_list: &'b ArgumentList<'b>,
    },
    Property {
        name: &'b str,
    },
}

/// What a condition that read `member` off `object` proves, by the
/// `-if-true` / `-if-false` tags the member carries on the receiver's class:
/// `$var->method()` with `@phpstan-assert-if-true Type $this`, or
/// `$sponsor->sponsored` whose `get` hook carries `@phpstan-assert-if-true
/// !null $this->sponsorName`.  A hook takes no arguments, so its tags can
/// only name the receiver and what is read off it.
///
/// The caller rules out a `?->` read in the branch where it was not `true`:
/// a `null` receiver makes it `null` too, which says nothing of the member.
fn collect_receiver_member_assertions(
    object: &Expression<'_>,
    member: ReceiverMember<'_>,
    function_returned_true: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    scope_resolver: &dyn Fn(&str) -> Vec<ResolvedType>,
    to_apply: &mut Vec<(crate::php_type::PhpType, bool, String)>,
) {
    use crate::types::AssertionKind;

    // The receiver is any subject the scope can key, not just a bare local:
    // `$this->scope->isInClass()` is the same promise about the same value,
    // and the guard is written that way wherever the scope is held in a
    // property.
    let Some(receiver_var) = condition_facts::expr_to_subject_key(object) else {
        return;
    };
    // A compound receiver is not a tracked local, so its type has to be
    // brought into the scope before it can be read.
    seed_synthetic_key_if_needed(&receiver_var, scope, ctx);
    let receiver_types = scope.get(&receiver_var).to_vec();
    if receiver_types.is_empty() {
        return;
    }
    // Collect assertions from all candidate classes.  What a class promises
    // about a member or an argument is kept apart per receiver entry: a
    // union receiver is only one of its classes, so the promise holds where
    // it was that class.
    let mut per_entry: Vec<(usize, crate::php_type::PhpType, bool, String)> = Vec::new();
    let mut class_entries = 0usize;
    for (entry, rt) in receiver_types.iter().enumerate() {
        // An intersection-typed receiver carries one entry per member, so
        // the class each entry names is looked up rather than the joined
        // `A&B` text, which is not a class.
        let Some(receiver) = resolve_receiver_class(rt, ctx) else {
            continue;
        };
        class_entries += 1;
        // Search the trait/parent chain for the member's assertions using
        // raw class loads only (a full merge would poison the shared
        // resolved-class cache mid-walk).
        let (method, hook_assertions) = match member {
            ReceiverMember::Method { name, .. } => {
                match condition_facts::find_assertion_method_in_chain(
                    &receiver,
                    name,
                    ctx.file.class_loader,
                    &mut Vec::new(),
                    0,
                ) {
                    Some((method, _)) => (Some(method), None),
                    None => continue,
                }
            }
            ReceiverMember::Property { name } => {
                match condition_facts::find_property_assertions_in_chain(
                    &receiver,
                    name,
                    ctx.file.class_loader,
                    &mut Vec::new(),
                    0,
                ) {
                    Some(found) => (None, Some(found)),
                    None => continue,
                }
            }
        };
        let tags: &[crate::types::TypeAssertion] = match (&method, &hook_assertions) {
            (Some(method), _) => method.type_assertions(),
            (None, Some(found)) => found,
            (None, None) => continue,
        };
        // The assertions name the receiver class's own templates (`Ok<TOk>
        // $this`), which a `Result<int, string>` receiver fills in.
        let receiver_subs = match rt.type_string.kind() {
            TypeKind::Generic(g) if !receiver.template_params.is_empty() => {
                crate::inheritance::build_generic_subs(&receiver, &g.args)
            }
            _ => HashMap::new(),
        };
        let assertions = merge_negated_exclusions(tags, function_returned_true);
        let skip_negations = negations_are_disjunctive(&assertions, function_returned_true);
        for assertion in assertions.iter() {
            let applies_positively = match assertion.kind {
                AssertionKind::IfTrue => function_returned_true,
                AssertionKind::IfFalse => !function_returned_true,
                AssertionKind::Always => continue,
            };
            if !applies_positively && (assertion.is_equality || skip_negations) {
                continue;
            }
            let should_exclude = assertion.negated ^ !applies_positively;
            // `static` is the class of the receiver, which may be below the
            // one its type names, so failing the check rules nothing out.
            if should_exclude
                && assertion.asserted_type.contains_late_bound()
                && !receiver.is_final_for_types()
            {
                continue;
            }
            let asserted_type = match (&method, &member) {
                (Some(method), ReceiverMember::Method { argument_list, .. }) => {
                    condition_facts::bind_call_templates(
                        &assertion.asserted_type,
                        method.template_params(),
                        &TemplateCallee::of_method(method),
                        argument_list,
                        &build_var_ctx("", ctx, scope_resolver),
                    )
                }
                _ => assertion.asserted_type.clone(),
            };
            let asserted_type = if receiver_subs.is_empty() {
                asserted_type
            } else {
                crate::type_engine::type_ops::conditional::drop_intersected_supertypes(
                    &asserted_type.substitute(&receiver_subs),
                    ctx.file.class_loader,
                )
            };
            // Resolve `self`/`static`/`$this` in the asserted type against
            // the *declaring* class (e.g. `Decimal`), not the enclosing class
            // (e.g. `Monetary`).  Without this, `@phpstan-assert-if-false
            // self<true> $this` on `Decimal::isZero()` would narrow
            // $denominator to `Monetary` instead of `Decimal`.
            let resolved_type = if asserted_type.contains_self_ref() {
                asserted_type.replace_self(&receiver.fqn())
            } else {
                asserted_type
            };
            if assertion.param_name == "$this" {
                // Narrows the receiver itself, as far as this entry goes: on
                // `ManyToOne|Other` each class's own tag speaks for the path
                // where the receiver was it.
                per_entry.push((entry, resolved_type, should_exclude, receiver_var.clone()));
            } else if let Some(path) = assertion.param_name.strip_prefix("$this->") {
                // `@phpstan-assert-if-true !null $this->getTraitReflection()`
                // on `isInTrait()` is a promise about a member read off the
                // *receiver*, so at the call site the subject is that same
                // read through the variable the call was written on.
                per_entry.push((
                    entry,
                    resolved_type,
                    should_exclude,
                    format!("{receiver_var}->{path}"),
                ));
            } else if let (Some(method), ReceiverMember::Method { argument_list, .. }) =
                (&method, &member)
            {
                let mut arg_vars = condition_facts::find_assertion_arg_variables(
                    argument_list,
                    &assertion.param_name,
                    &method.parameters,
                );
                if arg_vars.is_empty()
                    && condition_facts::assertion_rules_out_null(&resolved_type, should_exclude)
                {
                    arg_vars.extend(condition_facts::null_fallback_assertion_arg(
                        argument_list,
                        &assertion.param_name,
                        &method.parameters,
                    ));
                }
                for arg_var in arg_vars {
                    per_entry.push((entry, resolved_type.clone(), should_exclude, arg_var));
                }
            }
        }
    }
    // The entries of an intersection are one object that is every member at
    // once, so each member's promise holds outright.
    let intersection = receiver_types
        .iter()
        .all(|rt| matches!(rt.type_string.kind(), TypeKind::Intersection(_)));
    if class_entries <= 1 || intersection {
        to_apply.extend(
            per_entry
                .into_iter()
                .map(|(_, asserted, exclude, target)| (asserted, exclude, target)),
        );
    } else {
        apply_per_class_assertions(
            per_entry,
            class_entries,
            (&receiver_var, &receiver_types),
            scope,
            ctx,
            scope_resolver,
        );
    }
}

/// What a `str_contains()`, `str_starts_with()` or `str_ends_with()` that
/// returned `true` proves about its haystack, as the assertion and the
/// subject it is about.
///
/// A haystack that holds a non-empty needle is non-empty itself, and
/// non-falsy unless the needle is `'0'`.  A `$x ?? ''` (or `?? null`)
/// haystack proves the same of `$x`: the fallback holds no needle.  Only a
/// literal needle is read.
fn substring_check_subject(
    func_call: &FunctionCall<'_>,
) -> Option<(crate::php_type::PhpType, bool, String)> {
    let Expression::Identifier(ident) = func_call.function else {
        return None;
    };
    let name = bytes_to_str(ident.value()).trim_start_matches('\\');
    if !["str_contains", "str_starts_with", "str_ends_with"]
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
    {
        return None;
    }
    let argument = |position: usize, param: &str| {
        let mut positional = None;
        for (index, arg) in func_call.argument_list.arguments.iter().enumerate() {
            match arg {
                Argument::Named(named) if bytes_to_str(named.name.value) == param => {
                    return Some(named.value);
                }
                Argument::Positional(pos) if index == position && pos.ellipsis.is_none() => {
                    positional = Some(pos.value);
                }
                _ => {}
            }
        }
        positional
    };
    let needle = condition_facts::string_literal_value(argument(1, "needle")?)?;
    if needle.is_empty() {
        return None;
    }
    let haystack = argument(0, "haystack")?;
    let haystack = match haystack.unparenthesized() {
        Expression::Binary(bin)
            if bin.operator.is_null_coalesce()
                && (matches!(
                    bin.rhs.unparenthesized(),
                    Expression::Literal(Literal::Null(_))
                ) || condition_facts::string_literal_value(bin.rhs.unparenthesized())
                    .is_some_and(|fallback| fallback.is_empty())) =>
        {
            bin.lhs
        }
        other => other,
    };
    let key = condition_facts::expr_to_subject_key(haystack)?;
    let asserted = if needle == "0" {
        "non-empty-string"
    } else {
        "non-falsy-string"
    };
    Some((
        crate::php_type::PhpType::named(crate::atom::atom(asserted)),
        false,
        key,
    ))
}

/// Narrow each member or argument a union receiver's classes promise
/// something about by what every class promises, joined.
///
/// `per_entry` pairs each conclusion with the receiver entry whose class
/// drew it.  A subject that some class promises nothing about keeps what it
/// held, since the receiver may have been that class; one that every class
/// speaks for holds what any of them left it.
fn apply_per_class_assertions(
    per_entry: Vec<(usize, crate::php_type::PhpType, bool, String)>,
    class_entries: usize,
    (receiver, receiver_types): (&str, &[ResolvedType]),
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    scope_resolver: &dyn Fn(&str) -> Vec<ResolvedType>,
) {
    let mut targets: Vec<&str> = Vec::new();
    for (_, _, _, target) in &per_entry {
        if !targets.contains(&target.as_str()) {
            targets.push(target);
        }
    }
    for target in targets {
        let mut entries: Vec<usize> = per_entry
            .iter()
            .filter(|(_, _, _, t)| t == target)
            .map(|(entry, ..)| *entry)
            .collect();
        entries.dedup();
        if entries.len() < class_entries {
            continue;
        }
        let mut joined: Vec<ResolvedType> = Vec::new();
        for entry in entries {
            let mut conclusions: Vec<_> = per_entry
                .iter()
                .filter(|(e, _, _, t)| *e == entry && t == target)
                .collect();
            conclusions.sort_by_key(|(_, _, exclude, _)| *exclude);
            // A promise about the receiver itself is about the one class
            // this entry stands for, not the whole union, and a class it
            // rules out leaves nothing of that entry: `SystemActor|Visitor`
            // where `isSystem()` failed is the `Visitor` alone.
            if target == receiver {
                let mut narrowed = vec![receiver_types[entry].clone()];
                for (_, asserted, exclude, _) in conclusions {
                    narrow_to_assertion(
                        target,
                        &mut narrowed,
                        asserted,
                        *exclude,
                        ctx,
                        scope_resolver,
                    );
                }
                narrowed.retain(|rt| !rt.type_string.is_never());
                ResolvedType::extend_unique(&mut joined, narrowed);
                continue;
            }
            let mut branch = scope.clone();
            for (_, asserted, exclude, _) in conclusions {
                apply_assertion_to_key(
                    target,
                    asserted,
                    *exclude,
                    &mut branch,
                    ctx,
                    scope_resolver,
                );
            }
            let narrowed: Vec<ResolvedType> = branch
                .get(target)
                .iter()
                .filter(|rt| !rt.type_string.is_never())
                .cloned()
                .collect();
            ResolvedType::extend_unique(&mut joined, narrowed);
        }
        if !joined.is_empty() {
            scope.set(target, joined);
        }
    }
}

/// Run `narrow` once for each class `receiver_types` holds, with the
/// receiver pinned to that class, and join the scopes it leaves.
///
/// `None` when the receiver is one class, which `narrow` handles as it is.
/// A method each class declares for itself makes its own promises: where
/// `Foo::check()` asserts `string $this->value()` and `Bar::check()`
/// asserts nothing, a `Foo|Bar` receiver proves `string` only on the path
/// where it was a `Foo`.
pub(crate) fn narrow_per_receiver_class(
    receiver: &str,
    receiver_types: &[ResolvedType],
    scope: &ScopeState,
    mut narrow: impl FnMut(&mut ScopeState),
) -> Option<ScopeState> {
    let classes = receiver_types
        .iter()
        .filter(|rt| rt.class_info.is_some())
        .count();
    // The entries of an intersection are one object, not alternatives.
    let intersection = receiver_types
        .iter()
        .all(|rt| matches!(rt.type_string.kind(), TypeKind::Intersection(_)));
    if receiver_types.len() < 2 || classes < 2 || intersection {
        return None;
    }
    let mut branches: Vec<ScopeState> = Vec::with_capacity(receiver_types.len());
    for rt in receiver_types {
        let mut branch = scope.clone();
        branch.set(receiver, vec![rt.clone()]);
        narrow(&mut branch);
        branches.push(branch);
    }
    // A member path one class's promise brought into the scope is one the
    // other classes left at its declared type, which is what it reads as
    // once it is gone again.
    let added: Vec<String> = branches
        .iter()
        .flat_map(|branch| branch.locals.keys())
        .filter(|key| !scope.contains(key))
        .map(|key| key.to_string())
        .collect();
    for key in added {
        if !branches.iter().all(|branch| branch.contains(&key)) {
            for branch in &mut branches {
                branch.remove(&key);
            }
        }
    }
    ScopeState::join_all(branches)
}

/// Whether the tags that would be negated in this branch must instead be
/// left alone, because negating them one by one proves too much.
///
/// The tags a call carries for one outcome hold together, so when the
/// call has the other outcome only their conjunction is known to have
/// failed.  `-if-true Foo $a` plus `-if-true Bar $b` returning false means
/// `$a` is not a `Foo` *or* `$b` is not a `Bar`, which narrows neither on
/// its own.  A single tag is the one case where the negation is exact.
/// Equality tags are never negated, so they do not count.
fn negations_are_disjunctive(
    assertions: &[crate::types::TypeAssertion],
    function_returned_true: bool,
) -> bool {
    use crate::types::AssertionKind;
    let negated_kind = if function_returned_true {
        AssertionKind::IfFalse
    } else {
        AssertionKind::IfTrue
    };
    assertions
        .iter()
        .filter(|a| a.kind == negated_kind && !a.is_equality)
        .nth(1)
        .is_some()
}

/// The tags to read in this branch, with the exclusions it negates merged
/// into one where that keeps the negation exact.
///
/// `-if-true !null $v` plus `-if-true !false $v` says `$v` is neither, so
/// returning false means it was one of them: the two tags are the single
/// `-if-true !(null|false) $v`, whose negation is exact.  Only exclusions
/// about one subject merge this way; inclusions would need the meet of
/// their types, and tags about different subjects stay a disjunction.
fn merge_negated_exclusions(
    assertions: &[crate::types::TypeAssertion],
    function_returned_true: bool,
) -> std::borrow::Cow<'_, [crate::types::TypeAssertion]> {
    use crate::types::AssertionKind;
    use std::borrow::Cow;
    if !negations_are_disjunctive(assertions, function_returned_true) {
        return Cow::Borrowed(assertions);
    }
    let negated_kind = if function_returned_true {
        AssertionKind::IfFalse
    } else {
        AssertionKind::IfTrue
    };
    let mut negated = assertions
        .iter()
        .filter(|a| a.kind == negated_kind && !a.is_equality);
    let Some(first) = negated.next() else {
        return Cow::Borrowed(assertions);
    };
    if !first.negated || !negated.all(|a| a.negated && a.param_name == first.param_name) {
        return Cow::Borrowed(assertions);
    }
    let mut excluded: Vec<crate::php_type::PhpType> = Vec::new();
    for assertion in assertions
        .iter()
        .filter(|a| a.kind == negated_kind && !a.is_equality)
    {
        for member in assertion.asserted_type.union_members() {
            if !excluded.contains(member) {
                excluded.push(member.clone());
            }
        }
    }
    let mut merged: Vec<crate::types::TypeAssertion> = assertions
        .iter()
        .filter(|a| a.kind != negated_kind || a.is_equality)
        .cloned()
        .collect();
    merged.push(crate::types::TypeAssertion {
        asserted_type: crate::php_type::PhpType::union(excluded),
        ..first.clone()
    });
    Cow::Owned(merged)
}

/// The class a resolved receiver entry stands for, for looking up the
/// method whose docblock carries the assertion.
///
/// The entry's own `class_info` is the authority when it has one.  An
/// entry that only carries a type is looked up by the class it names,
/// except that an intersection (`A&B`) is not a class name — each member
/// is tried in turn, since the assertion may be declared on any of them.
fn resolve_receiver_class(
    rt: &ResolvedType,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Arc<crate::types::ClassInfo>> {
    if let Some(ci) = &rt.class_info {
        return Some(Arc::clone(ci));
    }
    if let TypeKind::Intersection(members) = rt.type_string.kind() {
        return members
            .iter()
            .find_map(|member| (ctx.file.class_loader)(Fqn::new(member.base_name()?)));
    }
    (ctx.file.class_loader)(Fqn::new(rt.type_string.base_name()?))
}
