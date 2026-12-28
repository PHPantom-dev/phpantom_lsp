use super::*;
use crate::class_lookup::Fqn;

/// Remove every class in `classes` from what `var_name` could hold, and
/// record each exclusion so a later check knows the branch ruled it out.
///
/// A negated `instanceof` does not eliminate `null`: `!$x instanceof Foo`
/// is true when `$x` is null, so `null` stays in the union.
///
/// A subject the exclusions empty is [exhausted](mark_exhausted): every
/// alternative it could hold was ruled out, as in the else of
/// `if ($v instanceof AbstractNode)` on a `$v` that was already an
/// `AbstractNode`, so the path cannot run.
///
/// With `exact` the check that failed was an identity comparison
/// (`$x::class === Foo::class`), which a subclass of `Foo` fails too, so
/// only a `Foo` that cannot be extended is ruled out.
pub(super) fn exclude_classes_in_scope(
    var_name: &str,
    classes: &[PhpType],
    exact: bool,
    var_ctx: &VarResolutionCtx<'_>,
    scope: &mut ScopeState,
) {
    let had_types = !scope.get(var_name).is_empty();
    let resolve = |hint: PhpType| {
        crate::type_engine::type_resolution::resolved_types_for_hint(
            hint,
            &var_ctx.current_class.fqn(),
            var_ctx.file.all_classes,
            var_ctx.file.class_loader,
        )
    };
    let mut results = split_iterable_alternatives(scope.get(var_name), resolve)
        .unwrap_or_else(|| scope.get(var_name).to_vec());
    if let Some(named) = resolve_class_naming_alternatives(&results, resolve) {
        results = named;
    }
    for cls in classes {
        condition_facts::exclude_instance_of(cls, exact, var_ctx, &mut results);
        if !exact {
            scope.record_exclusion(var_name, cls);
        }
    }
    if !results.is_empty() {
        scope.set(var_name, results);
    } else if had_types && !native_survives_exclusion(var_name, classes, exact, var_ctx, scope) {
        mark_exhausted_unless_missing(var_name, scope);
    }
}

/// Whether a value whose type only a docblock declares can still fail
/// every check in `classes` once its declaration is set aside.
///
/// The declaration is not enforced, so a check that rules out every
/// alternative it allows is the code guarding against it being wrong.
/// The value is then left as it was, the way PhpStorm reads such a guard,
/// unless what PHP itself enforces is ruled out too.
fn native_survives_exclusion(
    var_name: &str,
    classes: &[PhpType],
    exact: bool,
    var_ctx: &VarResolutionCtx<'_>,
    scope: &ScopeState,
) -> bool {
    let Some(native) = scope.native_bound(var_name) else {
        return false;
    };
    let mut native = crate::type_engine::type_resolution::resolved_types_for_hint(
        native.clone(),
        &var_ctx.current_class.fqn(),
        var_ctx.file.all_classes,
        var_ctx.file.class_loader,
    );
    if native.is_empty() {
        return true;
    }
    for cls in classes {
        condition_facts::exclude_instance_of(cls, exact, var_ctx, &mut native);
    }
    !native.is_empty()
}

/// `types` with every alternative that names a class only in its type
/// string replaced by the class it names, or `None` when none does.
///
/// An `instanceof` check filters a subject by the classes its entries
/// carry, so an alternative naming one only in its type string is
/// invisible to it: the check can neither keep it nor rule it out.
///
/// A `@template T of Foo` that nothing binds arrives exactly like that.
/// Resolution erases it to its bound for the class dimension — every
/// value of the parameter is a `Foo`, which is what the bound says — but
/// the type string keeps the parameter's own name, and the name is what
/// decides whether the alternative is carried beside the class or by it.
/// So `! $x instanceof Foo` left the parameter standing, and the value
/// kept an alternative the guard had ruled out.
///
/// An alternative that names no class at all (`int`, `null`, a class the
/// project does not ship) is left exactly as it was: an `instanceof`
/// check proves nothing about it, and replacing it with nothing would
/// erase what the scope already knew.
fn resolve_class_naming_alternatives(
    types: &[ResolvedType],
    resolve: impl Fn(PhpType) -> Vec<ResolvedType>,
) -> Option<Vec<ResolvedType>> {
    let named: Vec<Option<Vec<ResolvedType>>> = types
        .iter()
        .map(|rt| {
            if rt.class_info.is_some() {
                return None;
            }
            let resolved: Vec<ResolvedType> = resolve(rt.type_string.clone())
                .into_iter()
                .filter(|r| r.class_info.is_some())
                .collect();
            (!resolved.is_empty()).then_some(resolved)
        })
        .collect();
    if named.iter().all(Option::is_none) {
        return None;
    }
    let mut out = Vec::with_capacity(types.len());
    for (rt, named) in types.iter().zip(named) {
        match named {
            Some(resolved) => ResolvedType::extend_unique(&mut out, resolved),
            None => out.push(rt.clone()),
        }
    }
    Some(out)
}

/// The named alternatives of `types` when every non-null one names a type
/// no class can be loaded for (an unbound template parameter, or a class
/// the project does not ship), or `None` when any alternative is anything
/// else.
fn opaque_named_alternatives(
    types: &[ResolvedType],
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<PhpType>> {
    let mut names: Vec<PhpType> = Vec::new();
    for rt in types {
        if rt.class_info.is_some() {
            return None;
        }
        for member in rt.type_string.union_members() {
            if member.is_null() {
                continue;
            }
            let TypeKind::Named(name) = member.kind() else {
                return None;
            };
            if crate::php_type::is_keyword_type(name)
                || (ctx.file.class_loader)(Fqn::new(name)).is_some()
            {
                return None;
            }
            if !names.contains(member) {
                names.push(member.clone());
            }
        }
    }
    (!names.is_empty()).then_some(names)
}

/// `types` with each `iterable` alternative spelled out as the
/// `array|Traversable` it stands for, or `None` when it holds none.
///
/// An `instanceof` check filters a subject by the classes its entries
/// name, and an `iterable` names none, so the check could neither keep its
/// `Traversable` half (with the type arguments) nor rule it out.
/// `resolve` turns the split type back into entries that carry their
/// classes.  `is_array()` and `is_object()` split the same way, so the
/// `Traversable` half they leave behind is one a later `instanceof` can
/// filter.
pub(super) fn split_iterable_alternatives(
    types: &[ResolvedType],
    resolve: impl Fn(PhpType) -> Vec<ResolvedType>,
) -> Option<Vec<ResolvedType>> {
    let split: Vec<Option<PhpType>> = types
        .iter()
        .map(|rt| {
            rt.class_info
                .is_none()
                .then(|| rt.type_string.split_iterable())
                .flatten()
        })
        .collect();
    if split.iter().all(Option::is_none) {
        return None;
    }
    let mut out = Vec::with_capacity(types.len() + 1);
    for (rt, split) in types.iter().zip(split) {
        match split {
            Some(ty) => ResolvedType::extend_unique(&mut out, resolve(ty)),
            None => out.push(rt.clone()),
        }
    }
    Some(out)
}

/// Narrow every subject the `&&` chain's operands prove an
/// `instanceof`-style check about, and write the result to the scope.
///
/// Collecting across all operands before committing any of them is what
/// keeps a later operand from overwriting an earlier one when both narrow
/// the same subject: `$x instanceof Foo && $x instanceof Bar` has to end
/// up as `Foo&Bar`, not as whichever operand was looked at last.
///
/// Returns the subjects an operand pinned to a definite class, which is
/// what [`Condition::or`] reads to know whose type a disjunction further
/// along the chain must not widen back.
pub(super) fn commit_chain_instanceof<'b>(
    operands: &[&'b Expression<'b>],
    alias_extractions: &[Vec<AliasExtraction>],
    var_names: &[String],
    conjoined: &[String],
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<String> {
    let scope_resolver = scope.snapshot_resolver();
    let names = ctx.written_names();

    // Track which variables have been narrowed by instanceof across
    // `&&` operands so we can merge them, plus where each subject's
    // classes came from so the merge knows whether they are alternatives
    // or an intersection.
    //
    // Operands that prove a single class and operands that prove a set of
    // alternatives are kept apart, because `&&` intersects what its
    // operands prove and these two cannot be intersected by unioning them
    // into one list.  `$b instanceof A && ($cls === A::class || $b
    // instanceof B)` proves `$b` is an `A`; merging `B` in as a peer would
    // answer `A|B` and lose the very thing the first operand established.
    let mut instanceof_results: HashMap<String, Vec<ResolvedType>> = HashMap::new();
    let mut alternative_results: HashMap<String, Vec<ResolvedType>> = HashMap::new();
    let mut conjuncts: HashMap<String, Conjuncts> = HashMap::new();

    for (op_idx, operand) in operands.iter().enumerate() {
        for var_name in var_names {
            // Compound OR instanceof: `$x instanceof A || $x instanceof B`
            if let Some(classes) =
                condition_facts::try_extract_compound_or_instanceof(operand, var_name, &names)
                && !classes.is_empty()
            {
                let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
                let union = condition_facts::resolve_class_names_to_union(&classes, &var_ctx);
                if !union.is_empty() {
                    let entry = alternative_results.entry(var_name.clone()).or_default();
                    ResolvedType::extend_unique(
                        entry,
                        union.into_iter().map(ResolvedType::from_arc).collect(),
                    );
                }
                continue;
            }

            // The same disjunction reached through a boolean that stands
            // for it (`$isNode = $n instanceof Stmt || $n instanceof Expr;
            // if ($isNode)`).
            if let Some(alias) = alias_extractions[op_idx]
                .iter()
                .find(|a| a.subject == *var_name && !a.alternatives.is_empty())
            {
                let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
                let classes = alias_classes(alias);
                if alias.extraction.negated {
                    // `!$isNode` — no leg of the chain held, so every one
                    // of them is excluded.
                    exclude_classes_in_scope(var_name, &classes, false, &var_ctx, scope);
                } else {
                    let union = condition_facts::resolve_class_names_to_union(&classes, &var_ctx);
                    if !union.is_empty() {
                        let entry = alternative_results.entry(var_name.clone()).or_default();
                        ResolvedType::extend_unique(
                            entry,
                            union.into_iter().map(ResolvedType::from_arc).collect(),
                        );
                    }
                }
                continue;
            }

            // `$x instanceof $stmtClass` — the right-hand side is a value
            // holding the class name, so what it narrows to is whatever
            // that value's type says the class is.
            if let Some((rhs, negated)) =
                condition_facts::try_extract_dynamic_instanceof(operand, var_name)
            {
                let targets = dynamic_instanceof_targets(rhs, scope, ctx);
                if !targets.is_empty() {
                    let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
                    // The value may name a subclass of the class its type
                    // spells, so failing the check rules nothing out.
                    if !negated {
                        let mut resolved = Vec::new();
                        for target in &targets {
                            let mut single = Vec::new();
                            ResolvedType::apply_narrowing(&mut single, |classes| {
                                condition_facts::apply_instanceof_inclusion(
                                    target, false, &var_ctx, classes,
                                )
                            });
                            ResolvedType::extend_unique(&mut resolved, single);
                        }
                        // An operand that names no loadable class (an
                        // unsubstituted `@template T` is the common one)
                        // proves nothing, so the subject is left as it
                        // was rather than emptied.  The exception is a
                        // subject that names no class of its own (`object`,
                        // `mixed`, nothing known): there the operand's type
                        // is the whole answer, unloadable or not.
                        if resolved.is_empty()
                            && !class_alternatives(scope.get(var_name)).names_class
                        {
                            resolved = targets
                                .iter()
                                .filter(|t| matches!(t.kind(), TypeKind::Named(_)))
                                .cloned()
                                .map(ResolvedType::from_type_string)
                                .collect();
                        }
                        if !resolved.is_empty() {
                            if targets.len() > 1 {
                                ResolvedType::extend_unique(
                                    alternative_results.entry(var_name.clone()).or_default(),
                                    resolved,
                                );
                            } else {
                                ResolvedType::extend_unique(
                                    instanceof_results.entry(var_name.clone()).or_default(),
                                    resolved,
                                );
                                conjuncts.entry(var_name.clone()).or_default().operands += 1;
                            }
                        }
                    }
                    continue;
                }
            }

            // Single instanceof (including negated, is_a, get_class),
            // or a boolean that stands for one.
            if let Some(extraction) =
                condition_facts::try_extract_instanceof_with_negation(operand, var_name, &names)
                    .or_else(|| {
                        alias_extractions[op_idx]
                            .iter()
                            .find(|a| a.subject == *var_name)
                            .map(|a| a.extraction.clone())
                    })
            {
                let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
                if extraction.negated {
                    // Negated instanceof: apply exclusion to the current
                    // scope immediately (each negation removes one type).
                    exclude_classes_in_scope(
                        var_name,
                        std::slice::from_ref(&extraction.class_type),
                        extraction.exact,
                        &var_ctx,
                        scope,
                    );
                } else {
                    // Positive instanceof: resolve and accumulate into
                    // the per-variable union.  For a single operand this
                    // produces `[Foo]`; for `&& instanceof Bar` it
                    // accumulates `[Foo, Bar]`.
                    let mut single = Vec::new();
                    condition_facts::include_instance_of(
                        &extraction.class_type,
                        extraction.exact,
                        &var_ctx,
                        &mut single,
                    );
                    // `instanceof static` proves the late-bound class, which
                    // a subclass calling the method narrows further.
                    if extraction.class_type.is_named("static") {
                        for rt in &mut single {
                            rt.type_string = PhpType::static_of(&rt.type_string);
                        }
                    }
                    if narrowed_to_unloadable_class(&single) {
                        include_unloadable_class_in_scope(
                            var_name,
                            &extraction.class_type,
                            &var_ctx,
                            scope,
                        );
                        conjuncts.entry(var_name.clone()).or_default().operands += 1;
                    } else if !single.is_empty() {
                        let entry = instanceof_results.entry(var_name.clone()).or_default();
                        ResolvedType::extend_unique(entry, single);
                        let c = conjuncts.entry(var_name.clone()).or_default();
                        c.operands += 1;
                        c.allow_string |= extraction.allow_string;
                        c.exact |= extraction.exact;
                    }
                }
            }
        }
    }

    // A subject an operand proved a definite class for keeps that class:
    // every alternative the rest of the chain allows is one the definite
    // check already has to admit, so the definite class bounds them all
    // and is the safe answer.  Alternatives narrow the subject only when
    // nothing in the chain pinned it down.
    for (var_name, alternatives) in alternative_results {
        let entry = instanceof_results.entry(var_name).or_default();
        if entry.is_empty() {
            *entry = alternatives;
        }
    }

    // Apply the accumulated instanceof narrowing results to the scope.
    for (var_name, narrowed) in instanceof_results {
        // `$x instanceof A && $x instanceof B` proves both at once, so the
        // classes gathered across the operands are members of `A&B`
        // rather than alternatives a consumer may pick one of.
        let shape = CheckShape {
            intersected: conjuncts
                .get(&var_name)
                .is_some_and(Conjuncts::is_intersection),
            allow_string: conjuncts.get(&var_name).is_some_and(|c| c.allow_string),
            exact: conjuncts.get(&var_name).is_some_and(|c| c.exact),
            conjoined: conjoined.contains(&var_name),
        };
        let late_bound: Vec<PhpType> = narrowed
            .iter()
            .filter(|rt| matches!(rt.type_string.kind(), TypeKind::StaticType(..)))
            .map(|rt| rt.type_string.clone())
            .collect();
        commit_instanceof_narrowing(&var_name, narrowed, shape, scope, ctx, &scope_resolver);
        // A subject already of the class `static` is bound over keeps that
        // class through the filter, where the check proved the late-bound
        // one.
        if !late_bound.is_empty() {
            let mut entries = scope.get(&var_name).to_vec();
            let mut changed = false;
            for rt in &mut entries {
                if let Some(bound) = late_bound
                    .iter()
                    .find(|lb| PhpType::static_of(&rt.type_string) == **lb)
                    && matches!(
                        rt.type_string.kind(),
                        TypeKind::Named(_) | TypeKind::Generic(_)
                    )
                {
                    rt.type_string = bound.clone();
                    changed = true;
                }
            }
            if changed {
                scope.set(&var_name, entries);
            }
        }
    }

    conjuncts.into_keys().collect()
}

/// Whether an inclusion came back as a class that could not be loaded:
/// entries that carry a name but no `ClassInfo`.
pub(super) fn narrowed_to_unloadable_class(narrowed: &[ResolvedType]) -> bool {
    !narrowed.is_empty() && narrowed.iter().all(|rt| rt.class_info.is_none())
}

/// Narrow `var_name` in the scope by a successful check against a class
/// that cannot be loaded.
///
/// With no `ClassInfo` there is no hierarchy for
/// [`commit_instanceof_narrowing`] to filter by, so the subject keeps the
/// alternatives that name the class, or becomes the class when none does.
pub(super) fn include_unloadable_class_in_scope(
    var_name: &str,
    class_type: &PhpType,
    var_ctx: &VarResolutionCtx<'_>,
    scope: &mut ScopeState,
) {
    let mut results = scope.get(var_name).to_vec();
    condition_facts::include_instance_of(class_type, false, var_ctx, &mut results);
    scope.set(var_name, results);
}

/// The classes `$subject instanceof <value>` narrows to, when the
/// right-hand side is a value rather than a literal class name.
///
/// A `class-string<T>` names `T`; a union of them names each `T` as an
/// alternative; and an object-typed right-hand side stands for its own
/// class, which is what `$node instanceof $other` checks.  A bare
/// `class-string` or plain `string` names nothing, so the check proves
/// nothing and the subject is left alone.
pub(super) fn dynamic_instanceof_targets(
    rhs: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx = build_var_ctx("", ctx, &scope_resolver);
    let Some(resolved) =
        crate::type_engine::variable::resolution::resolve_arg_raw_type(rhs, &var_ctx)
    else {
        return Vec::new();
    };

    let mut targets = Vec::new();
    for member in resolved.union_members() {
        let target = match member.kind() {
            TypeKind::ClassString(Some(inner)) | TypeKind::InterfaceString(Some(inner)) => {
                inner.clone()
            }
            // A string literal names its class outright.
            TypeKind::Literal(_) => {
                match member.as_literal().and_then(LiteralValue::string_content) {
                    Some(name) if !name.is_empty() => {
                        PhpType::named(atom(name.trim_start_matches('\\')))
                    }
                    _ => continue,
                }
            }
            // An object-typed operand stands for its own class.  A
            // keyword type (`string`, `object`, `mixed`) names no class,
            // so the check proves nothing about the subject.
            TypeKind::Named(_) | TypeKind::Generic { .. } if !member.is_keyword() => member.clone(),
            _ => continue,
        };
        if !targets.contains(&target) {
            targets.push(target);
        }
    }
    targets
}

/// Write the outcome of a *successful* `instanceof` check on `var_name`
/// into the scope.
///
/// `narrowed` holds the classes the check proves the value is; the
/// variable's current types decide how they combine with what was already
/// known.  Both polarities of the check reach this: a positive
/// `instanceof` in a truthy branch, and the fall-through of a
/// `if (!$x instanceof T) { return; }` guard, which proves exactly the
/// same thing.  Keeping one implementation is what stops the guard form
/// from drifting back into *adding* `T` to the union instead of
/// filtering it down to `T`.
pub(super) fn commit_instanceof_narrowing(
    var_name: &str,
    mut narrowed: Vec<ResolvedType>,
    shape: CheckShape,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    scope_resolver: &dyn Fn(&str) -> Vec<ResolvedType>,
) {
    let CheckShape {
        intersected,
        allow_string,
        exact,
        conjoined,
    } = shape;
    scope.prove_offset(var_name);
    if intersected {
        ResolvedType::tag_as_intersection(&mut narrowed);
    }
    if narrowed.is_empty() {
        // Empty narrowed list means the target was unresolvable.
        scope.set_untyped(var_name);
        return;
    }

    let split_existing =
        split_iterable_alternatives(scope.get(var_name), |hint| ctx.resolved_types_for(hint));
    let existing = split_existing
        .as_deref()
        .unwrap_or_else(|| scope.get(var_name));
    if existing.is_empty() {
        // Untyped variable — instanceof provides the type.
        scope.set(var_name, with_required_classes(narrowed, ctx));
        return;
    }

    // `is_a($x, C::class, true)` also passes when `$x` is a
    // `class-string<C>`, so a string alternative already in the subject's
    // type must survive every path below that would otherwise replace the
    // whole union with just the checked class.
    // `apply_class_string_guard_narrowing` (run right after this pass)
    // turns the preserved string alternative into `class-string<C>`.
    let string_alt = if allow_string {
        string_alternatives(existing)
    } else {
        Vec::new()
    };
    let with_string_alt = |mut result: Vec<ResolvedType>| -> Vec<ResolvedType> {
        if !string_alt.is_empty() {
            ResolvedType::extend_unique(&mut result, string_alt.clone());
        }
        result
    };

    // A successful check rules out every alternative that cannot be an
    // object, and an `object`/`mixed` alternative says nothing the checked
    // class does not already say.  When that leaves no class alternative
    // to filter down to, the check's conclusion is the whole answer:
    // `object|string` (the shape a route parameter arrives as) becomes the
    // checked class instead of growing it as one more alternative.  `null`
    // counts as ruled out too, so `?object` is as uninformative as bare
    // `object`.
    //
    // A subject with no object alternative at all is deliberately left to
    // the passes that run after this one: `is_a($s, C::class, true)` on a
    // `string` proves a `class-string<C>`, not a `C`.
    let ClassAlternatives {
        names_class,
        broad_object,
        callable_only,
    } = class_alternatives(existing);
    if !names_class && broad_object {
        let narrowed = if callable_only {
            callable_instances(narrowed, ctx.file.class_loader)
        } else {
            narrowed
        };
        let result = with_string_alt(with_required_classes(narrowed, ctx));
        if result.is_empty() {
            mark_exhausted(var_name, scope);
        } else {
            scope.set(var_name, result);
        }
        return;
    }

    // The other half of that rule: a subject that can only hold a string
    // has no object alternative for the checked class to filter down to,
    // so `is_a($s, C::class, true)` proves a `class-string<C>` and
    // nothing more.  Leave it to `apply_class_string_guard_narrowing`,
    // which runs right after this pass — adding `C` here would put an
    // object alternative into a value that is definitely a string.
    if allow_string && !string_alt.is_empty() && !names_class {
        return;
    }

    let narrowed_fqns: Vec<String> = narrowed
        .iter()
        .filter_map(|rt| rt.class_info.as_ref().map(|c| c.fqn().to_string()))
        .collect();

    if let Some(filtered) =
        filter_to_checked_classes(existing, &narrowed, &narrowed_fqns, exact, intersected, ctx)
    {
        // Every surviving entry was `null`, which a successful check
        // rules out: the checked classes are the whole answer.
        let result = if filtered.is_empty() {
            narrowed
        } else {
            filtered
        };
        scope.set(var_name, with_string_alt(result));
        return;
    }

    // A template parameter nothing binds (`@template T`) names no class
    // the check could filter by, and neither does a class the project does
    // not ship.  A value that passes the check is both at once, `A&T`,
    // which is also what lets the join after the `if` fold it back into
    // the bare `T` rather than leave `T|A` behind.
    if let Some(opaque) = opaque_named_alternatives(existing, ctx) {
        let both = intersect_with_opaque(&narrowed, &opaque);
        scope.set(var_name, with_string_alt(both));
        return;
    }

    if string_alt.is_empty()
        && narrowed.iter().all(|rt| rt.class_info.is_some())
        && condition_facts::instance_check_rules_out_all(
            existing,
            narrowed.iter().filter_map(|rt| rt.class_info.as_deref()),
            exact,
            ctx.file.class_loader,
        )
    {
        // A type only a docblock declares can be wrong, and the check is
        // how the code guards against that: the value that passes it is
        // the checked class.  Only what PHP itself enforces proves the
        // path cannot run.
        let native_admits = scope.native_bound(var_name).is_some_and(|native| {
            let native = ctx.resolved_types_for(native.clone());
            native.is_empty()
                || !condition_facts::instance_check_rules_out_all(
                    &native,
                    narrowed.iter().filter_map(|rt| rt.class_info.as_deref()),
                    exact,
                    ctx.file.class_loader,
                )
        });
        if native_admits {
            scope.set(var_name, with_required_classes(narrowed, ctx));
        } else {
            mark_exhausted(var_name, scope);
        }
        return;
    }

    // An earlier conjunct of the same chain proved the class the subject
    // holds, and this one proves an unrelated class: the value the branch
    // runs on is both.  `$x instanceof Foobar && $x instanceof Barfoo` keeps
    // the members of both, as the two checks spelled side by side promise.
    // A subject declared as an intersection is one value in the same way:
    // `A&B` that passes `instanceof C` is `A&B&C`, not `C` alone.
    if (conjoined || is_one_intersection_value(existing))
        && !narrowed_fqns.iter().any(|checked| {
            existing.iter().any(|rt| {
                rt.class_info.as_ref().is_some_and(|cls| {
                    crate::class_lookup::is_subtype_of_names(
                        checked,
                        &cls.fqn(),
                        ctx.file.class_loader,
                    )
                })
            })
        })
    {
        let mut both: Vec<ResolvedType> = existing
            .iter()
            .filter(|rt| rt.class_info.is_some())
            .cloned()
            .collect();
        ResolvedType::extend_unique(&mut both, narrowed);
        ResolvedType::tag_as_intersection(&mut both);
        scope.set(var_name, with_string_alt(both));
        return;
    }

    // An intersection value checked against a subclass of one of its
    // classes trades that class for the subclass and keeps the rest:
    // `Box<int>&Quacks` that passes `instanceof SubBox` is
    // `SubBox&Quacks`.  Alternatives from a `||` chain would each need
    // their own copy of the rest, so only a single checked class (or
    // classes the check proved all at once) is folded in here.
    if (intersected || narrowed.len() == 1) && is_one_intersection_value(existing) {
        let mut both: Vec<ResolvedType> = existing
            .iter()
            .filter(|rt| {
                rt.class_info.as_ref().is_some_and(|cls| {
                    !narrowed_fqns.iter().any(|checked| {
                        crate::class_lookup::is_subtype_of_names(
                            checked,
                            &cls.fqn(),
                            ctx.file.class_loader,
                        )
                    })
                })
            })
            .cloned()
            .collect();
        if !both.is_empty() {
            ResolvedType::extend_unique(&mut both, narrowed);
            ResolvedType::tag_as_intersection(&mut both);
            scope.set(var_name, with_string_alt(both));
            return;
        }
    }

    let results = include_checked_classes(
        existing,
        &narrowed_fqns,
        intersected,
        var_name,
        ctx,
        scope_resolver,
    );
    if !results.is_empty() {
        scope.set(var_name, with_string_alt(results));
    } else {
        // Fallback: use the narrowed types directly.
        scope.set(var_name, with_string_alt(narrowed));
    }
}

/// Whether `existing` is the per-class entries of a single intersection
/// value (`A&B` resolves to one entry per class, each carrying the whole
/// intersection) rather than alternatives a union offers.
fn is_one_intersection_value(existing: &[ResolvedType]) -> bool {
    let Some((first, rest)) = existing.split_first() else {
        return false;
    };
    !rest.is_empty()
        && matches!(first.type_string.kind(), TypeKind::Intersection(_))
        && existing
            .iter()
            .all(|rt| rt.class_info.is_some() && rt.type_string == first.type_string)
}

/// `narrowed`, with each interface carrying `@phpstan-require-extends`
/// spelled out as the interface intersected with the class it requires.
///
/// The check's target is resolved without that class, so that a subject
/// already of the class narrows to the intersection rather than staying
/// as it was.  When the check alone says what the value is (the subject
/// was untyped, `object` or `mixed`), the required class has to come back,
/// or the members every implementor inherits from it go missing.
fn with_required_classes(
    narrowed: Vec<ResolvedType>,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    if !narrowed.iter().any(|rt| {
        rt.class_info
            .as_ref()
            .is_some_and(|c| c.kind == crate::types::ClassLikeKind::Interface)
    }) {
        return narrowed;
    }
    let mut out = Vec::with_capacity(narrowed.len());
    for rt in narrowed {
        let Some(cls) = rt
            .class_info
            .clone()
            .filter(|c| c.kind == crate::types::ClassLikeKind::Interface)
            .filter(|_| matches!(rt.type_string.kind(), TypeKind::Named(_)))
        else {
            ResolvedType::push_unique(&mut out, rt);
            continue;
        };
        let classes = crate::type_engine::type_ops::resolution::with_trait_requirements(
            vec![cls],
            ctx.file.all_classes,
            ctx.file.class_loader,
        );
        if classes.len() == 1 {
            ResolvedType::push_unique(&mut out, rt);
            continue;
        }
        ResolvedType::extend_unique(
            &mut out,
            ResolvedType::from_classes_with_hint(classes, rt.type_string),
        );
    }
    out
}

/// Narrow the subject of a subclass check that held
/// (`is_subclass_of($x, Foo::class)`, `get_parent_class($x) === Foo::class`)
/// to an instance of `Foo`, and, when the check accepts class names, its
/// string half to `class-string<Foo>`.
///
/// The check failing proves nothing, since a value that is no strict
/// subclass can still be a `Foo`, so only the reading where it held
/// narrows: every operand of a `&&` chain that held, or the whole
/// condition when it failed.
pub(super) fn apply_subclass_check_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let operands = if truthy {
        collect_and_chain_operands(condition)
    } else {
        vec![condition]
    };
    let mut checks: Vec<(String, condition_facts::SubclassCheck<'b>)> = Vec::new();
    for operand in operands {
        for var_name in condition_subject_keys(operand, scope) {
            if let Some(check) = condition_facts::try_extract_subclass_check(operand, &var_name)
                && truthy != check.negated
            {
                checks.push((var_name, check));
            }
        }
    }
    for (var_name, check) in checks {
        let targets = match check.class {
            condition_facts::CheckedClass::Name(name) => {
                vec![ctx.written_names().class_type(&name)]
            }
            condition_facts::CheckedClass::Value(value) => {
                dynamic_instanceof_targets(value, scope, ctx)
            }
        };
        if targets.is_empty() {
            narrow_to_subclass_of_some_class(&var_name, check.allow_string, scope);
            continue;
        }
        narrow_to_subclass_of(&var_name, &targets, check.allow_string, scope, ctx);
    }
}

/// Write a passed subclass check against `targets` into `var_name`'s type.
fn narrow_to_subclass_of(
    var_name: &str,
    targets: &[PhpType],
    allow_string: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
    let mut objects: Vec<ResolvedType> =
        condition_facts::resolve_class_names_to_union(targets, &var_ctx)
            .into_iter()
            .map(ResolvedType::from_arc)
            .collect();
    // A class no loader knows (an unbound `@template T` is the common one)
    // still says what the value is, as long as the subject names no class
    // of its own for it to be weighed against.
    let names_class = class_alternatives(scope.get(var_name)).names_class;
    if objects.is_empty() && !names_class {
        objects = targets
            .iter()
            .filter(|t| matches!(t.kind(), TypeKind::Named(_)))
            .cloned()
            .map(ResolvedType::from_type_string)
            .collect();
    }
    let class_string = PhpType::union(
        targets
            .iter()
            .map(|t| PhpType::class_string(Some(t.clone())))
            .collect(),
    );
    if scope.get(var_name).is_empty() {
        // Nothing known about the subject: it is whatever the check
        // proves, an instance or the name of one.
        if allow_string {
            objects.push(ResolvedType::from_type_string(class_string));
        }
        if !objects.is_empty() {
            scope.set(var_name, objects);
        }
        return;
    }
    // A class no loader knows, weighed against a subject that names classes
    // of its own, is kept by name: the alternatives naming it survive, and
    // when none does the value is that class.
    if objects.is_empty() && names_class {
        let existing = scope.get(var_name).to_vec();
        let mut narrowed: Vec<ResolvedType> = Vec::new();
        for target in targets {
            let mut results = existing.clone();
            condition_facts::include_instance_of(target, false, &var_ctx, &mut results);
            ResolvedType::extend_unique(&mut narrowed, results);
        }
        narrowed.retain(|rt| !rt.type_string.is_subtype_of(&PhpType::string()));
        if allow_string {
            ResolvedType::extend_unique(&mut narrowed, string_alternatives(&existing));
        }
        if !narrowed.is_empty() {
            scope.set(var_name, narrowed);
        }
    }
    // A subject that can only be a class name (a `class-string<Foo>`
    // carries `Foo` for `new $x` to read) has no object half to narrow.
    let names_only = scope
        .get(var_name)
        .iter()
        .all(|rt| rt.type_string.is_subtype_of(&PhpType::string()));
    if !objects.is_empty() && !names_only {
        commit_instanceof_narrowing(
            var_name,
            objects,
            CheckShape {
                allow_string,
                ..CheckShape::default()
            },
            scope,
            ctx,
            &scope_resolver,
        );
    }
    if allow_string {
        let checked_fqn = match targets {
            [single] => single.class_name(),
            _ => None,
        };
        narrow_string_half_to_class_string(var_name, &class_string, checked_fqn, scope, ctx);
    }
}

/// Write a passed subclass check against a class nothing names into
/// `var_name`'s type: an object stays an object, a class name becomes a
/// `class-string`, and everything that can be neither drops out.
fn narrow_to_subclass_of_some_class(var_name: &str, allow_string: bool, scope: &mut ScopeState) {
    let class_string = || ResolvedType::from_type_string(PhpType::class_string(None));
    let existing = scope.get(var_name);
    if existing.is_empty() {
        let mut both = vec![ResolvedType::from_type_string(PhpType::object())];
        if allow_string {
            both.push(class_string());
        }
        scope.set(var_name, both);
        return;
    }
    let mut kept: Vec<ResolvedType> = Vec::with_capacity(existing.len());
    for rt in existing {
        if rt.class_info.is_some() && !rt.type_string.is_subtype_of(&PhpType::string()) {
            ResolvedType::push_unique(&mut kept, rt.clone());
            continue;
        }
        for member in rt.type_string.union_members() {
            let mixed = member.is_mixed();
            let stringy = member.is_subtype_of(&PhpType::string());
            if mixed {
                ResolvedType::push_unique(
                    &mut kept,
                    ResolvedType::from_type_string(PhpType::object()),
                );
            } else if !stringy && !crate::types::never_an_object(member) {
                ResolvedType::push_unique(
                    &mut kept,
                    ResolvedType::from_type_string(member.clone()),
                );
            }
            if allow_string && (mixed || stringy) {
                let narrowed = if member.unwrap_class_string_inner().is_some() {
                    ResolvedType::from_type_string(member.clone())
                } else {
                    class_string()
                };
                ResolvedType::push_unique(&mut kept, narrowed);
            }
        }
    }
    if !kept.is_empty() {
        scope.set(var_name, kept);
    }
}

/// The string half of the subject's alternatives, which an
/// `is_a($x, C::class, true)` check lets through as a class name.  It can
/// be a whole entry (`string`) or one member of a broader union carried by
/// a single entry (`object|string`), so it is pulled out at the
/// union-member level rather than requiring the whole entry to be
/// string-only.
fn string_alternatives(existing: &[ResolvedType]) -> Vec<ResolvedType> {
    existing
        .iter()
        .filter(|rt| rt.class_info.is_none())
        .filter_map(|rt| {
            // A `mixed` value may be a class name as much as an object,
            // so it keeps a string half for the class-string pass too.
            let stringy: Vec<PhpType> = rt
                .type_string
                .union_members()
                .into_iter()
                .filter_map(|m| {
                    if m.is_mixed() {
                        Some(PhpType::string())
                    } else {
                        m.is_subtype_of(&PhpType::string()).then(|| m.clone())
                    }
                })
                .collect();
            match stringy.len() {
                0 => None,
                1 => Some(ResolvedType::from_type_string(
                    stringy.into_iter().next().unwrap(),
                )),
                _ => Some(ResolvedType::from_type_string(PhpType::union(stringy))),
            }
        })
        .collect()
}

/// What the subject's alternatives say about the object a class check can
/// find it holding.
#[derive(Default)]
struct ClassAlternatives {
    /// Some alternative names a class.
    names_class: bool,
    /// Some alternative is an object of no known class (nullable or not):
    /// `object`, `mixed`, or a callable, which may be an object.
    broad_object: bool,
    /// Every such alternative is a callable, so the object a check finds
    /// there is one that can be called.
    callable_only: bool,
}

fn class_alternatives(existing: &[ResolvedType]) -> ClassAlternatives {
    let mut found = ClassAlternatives {
        callable_only: true,
        ..ClassAlternatives::default()
    };
    for rt in existing {
        if rt.class_info.is_some() {
            found.names_class = true;
            return found;
        }
        for member in rt.type_string.union_members() {
            if !member.top_level_class_names().is_empty() {
                found.names_class = true;
                return found;
            }
            let bare = member.non_null_type();
            let bare = bare.as_ref().unwrap_or(member);
            let callable = match bare.kind() {
                TypeKind::Named(n) => {
                    n.eq_ignore_ascii_case("callable") || n.eq_ignore_ascii_case("callable-object")
                }
                TypeKind::Callable(c) => !c.is_closure(),
                _ => false,
            };
            if callable || bare.is_named_ci("mixed") || bare.is_named_ci("object") {
                found.broad_object = true;
                found.callable_only &= callable;
            }
        }
    }
    found.callable_only &= found.broad_object;
    found
}

/// The instances of the checked classes a callable can be: a class that
/// declares `__invoke` as it is, any other class only through a subclass
/// that declares one (`Foo&callable`), and a class that cannot have such a
/// subclass not at all.
fn callable_instances(
    narrowed: Vec<ResolvedType>,
    loader: &crate::class_lookup::ResolvedClassLoader<'_>,
) -> Vec<ResolvedType> {
    narrowed
        .into_iter()
        .filter_map(|mut rt| {
            let Some(cls) = rt.class_info.as_deref() else {
                return Some(rt);
            };
            if condition_facts::declares_invoke(cls, loader) {
                return Some(rt);
            }
            if cls.is_final_for_types() || cls.kind == crate::types::ClassLikeKind::Enum {
                return None;
            }
            rt.type_string =
                PhpType::intersection(vec![rt.type_string.clone(), PhpType::callable()]);
            Some(rt)
        })
        .collect()
}

/// Filter the subject's class alternatives down to the ones that pass the
/// check, or `None` when none passes outright.  The result has `null`
/// stripped, since a successful check guarantees non-null, and may be
/// empty when nothing else was left.
///
/// Typed variable — filter the existing union to only types present in
/// the narrowed set.  This correctly handles both single instanceof
/// (`Dog|Cat` → `Dog`) and OR instanceof (`Dog|Cat|Other` → `Dog|Cat`).
/// When the narrowed type is NOT in the existing union (e.g.
/// `MockInterface` narrowed to `MolliePayment`), this is an intersection
/// case, which [`include_checked_classes`] handles.
fn filter_to_checked_classes(
    existing: &[ResolvedType],
    narrowed: &[ResolvedType],
    narrowed_fqns: &[String],
    exact: bool,
    intersected: bool,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    // Keep existing entries whose class is in the narrowed set, or is a
    // subtype of one — a `VarLikeIdentifier` alternative passes
    // `instanceof Identifier` and stays as itself, being the more specific
    // of the two.  An exact check (`get_class($x) === Identifier::class`)
    // pins the identity instead, and there the subclass does not pass.
    //
    // A kept entry's own type_string may still be the whole pre-check union
    // (a conditional return type resolves to one entry naming a class and
    // listing an array alternative beside it), so restrict it to the
    // surviving classes as well.  Strip null on top because a successful
    // instanceof check guarantees the value is non-null (`?Foo` → `Foo`).
    let passes_check = |fqn: &str| {
        narrowed_fqns.iter().any(|n| {
            n == fqn
                || (!exact
                    && crate::class_lookup::is_subtype_of_names(fqn, n, ctx.file.class_loader))
        })
    };
    let survives = |name: &str| {
        narrowed.iter().any(|rt| {
            rt.class_info
                .as_ref()
                .is_some_and(|c| c.name == name || c.fqn() == name)
        }) || passes_check(name)
    };
    //
    // An alternative that fails the check can still pass it through a
    // subclass: on `SomeClass|SomeInterface`, `instanceof SomeInterface`
    // also admits a `SomeClass` subclass implementing the interface.  That
    // half becomes the intersection, carried by one entry per class so
    // member lookup sees both, and is judged beside the alternatives that
    // passed outright (`SomeClass&SomeInterface|SomeInterface`).  When no
    // alternative passes outright, `include_checked_classes` decides
    // instead.
    //
    // A template alternative is still the template once the check narrows
    // it, the way PHPStan narrows one: a template bounded by a union is
    // narrowed alternative by alternative and keeps what is left as its
    // bound (`T of A|C` that is a `B extends A` is a `T of B`), and one
    // with a single bound is both at once (`T of A` that is a `B` is
    // `B&T`).  Either way the alternative survives the check, so the
    // template is not left to `include_checked_classes`, which knows only
    // the classes.
    //
    // An entry whose type is an intersection is one of the entries that
    // carry a single value that is every class the intersection names at
    // once, so it passes when any of those classes does, and stays the
    // intersection it was: `Other&Plain` checked against `Plain` is still
    // `Other&Plain`, whichever entry carries it, rather than having `Plain`
    // intersected onto it again.
    let intersection_passes = |ty: &PhpType| {
        let non_null = ty.non_null_type();
        let ty = non_null.as_ref().unwrap_or(ty);
        matches!(ty.kind(), TypeKind::Intersection(_))
            && ty
                .intersection_members()
                .iter()
                .any(|member| member.base_name().is_some_and(passes_check))
    };
    let mut filtered: Vec<ResolvedType> = Vec::with_capacity(existing.len());
    let mut any_passed = false;
    for rt in existing {
        let Some(cls) = rt.class_info.as_ref() else {
            continue;
        };
        let template = rt.type_string.as_template_param().map(|(name, bound)| {
            let union_bound = matches!(bound.kind(), TypeKind::Union(_) | TypeKind::Nullable(_))
                || existing
                    .iter()
                    .filter(|other| {
                        other
                            .type_string
                            .as_template_param()
                            .is_some_and(|(other_name, _)| other_name == name)
                    })
                    .nth(1)
                    .is_some();
            (name, union_bound)
        });
        let fqn = cls.fqn();
        let passes = passes_check(&fqn) || intersection_passes(&rt.type_string);
        let mut rt = rt.clone();
        if passes {
            rt.restrict_type_string_to_classes(&survives);
        } else if !exact && !intersected {
            rt.restrict_type_string_to_classes(&|name: &str| name == cls.name || name == fqn);
        } else {
            continue;
        }
        if let Some(non_null) = rt.type_string.non_null_type() {
            rt.type_string = non_null;
        }
        if passes {
            any_passed = true;
            filtered.push(rt);
            continue;
        }
        for checked in narrowed {
            let Some(checked_cls) = checked.class_info.as_ref() else {
                continue;
            };
            // A checked class below this alternative is what that half
            // narrows to: `Animal&Dog` is just `Dog`.
            if crate::class_lookup::is_subtype_of_names(
                &checked_cls.fqn(),
                &fqn,
                ctx.file.class_loader,
            ) {
                let narrowed_to = match template {
                    Some((name, true)) => Some(PhpType::narrowed_template(
                        name,
                        checked.type_string.clone(),
                    )),
                    Some((_, false)) => Some(PhpType::intersection(vec![
                        checked.type_string.clone(),
                        rt.type_string.clone(),
                    ])),
                    None => None,
                };
                if let Some(type_string) = narrowed_to {
                    any_passed = true;
                    ResolvedType::extend_unique(
                        &mut filtered,
                        vec![ResolvedType {
                            type_string,
                            ..checked.clone()
                        }],
                    );
                } else if !filtered.iter().any(|f| {
                    f.class_info
                        .as_ref()
                        .is_some_and(|c| c.fqn() == checked_cls.fqn())
                }) {
                    filtered.push(checked.clone());
                }
                continue;
            }
            if !condition_facts::can_share_instance(cls, checked_cls) {
                continue;
            }
            let own = match (template, rt.type_string.as_template_param()) {
                (Some((_, true)), Some((_, bound))) => bound.clone(),
                _ => rt.type_string.clone(),
            };
            let both = condition_facts::class_first_intersection(
                (own, cls),
                (checked.type_string.clone(), checked_cls),
            );
            let both = match template {
                Some((name, true)) => PhpType::narrowed_template(name, both),
                _ => both,
            };
            any_passed |= template.is_some();
            filtered.push(ResolvedType {
                type_string: both.clone(),
                ..rt.clone()
            });
            filtered.push(ResolvedType {
                type_string: both,
                ..checked.clone()
            });
        }
    }

    if !any_passed || filtered.is_empty() {
        return None;
    }
    // Filter matched — use the filtered results (preserves richer type
    // info from original resolution).  Also strip bare `null` entries:
    // a successful instanceof check guarantees non-null, so `null`
    // entries added by `from_classes_with_hint` must be removed.
    let mut filtered: Vec<ResolvedType> = filtered
        .into_iter()
        .filter(|rt| !rt.type_string.is_null())
        .collect();
    if intersected {
        ResolvedType::tag_as_intersection(&mut filtered);
    }
    Some(filtered)
}

/// Each checked class intersected with each opaque name the subject is
/// known by (see [`opaque_named_alternatives`]).
fn intersect_with_opaque(narrowed: &[ResolvedType], opaque: &[PhpType]) -> Vec<ResolvedType> {
    let mut intersected: Vec<ResolvedType> = Vec::with_capacity(narrowed.len());
    for checked in narrowed {
        for name in opaque {
            ResolvedType::extend_unique(
                &mut intersected,
                vec![ResolvedType {
                    type_string: PhpType::intersection(vec![
                        checked.type_string.clone(),
                        name.clone(),
                    ]),
                    ..checked.clone()
                }],
            );
        }
    }
    intersected
}

/// No overlap between existing and narrowed types.  This is the
/// intersection case (e.g. MockInterface narrowed to MolliePayment).
/// Use apply_instanceof_inclusion which produces the intersection when
/// one side is an interface.
fn include_checked_classes(
    existing: &[ResolvedType],
    narrowed_fqns: &[String],
    intersected: bool,
    var_name: &str,
    ctx: &ForwardWalkCtx<'_>,
    scope_resolver: &dyn Fn(&str) -> Vec<ResolvedType>,
) -> Vec<ResolvedType> {
    let mut results = existing.to_vec();
    // Apply all narrowed classes as a single group by building a union type.
    let union_type = if narrowed_fqns.len() == 1 {
        PhpType::named(atom(&narrowed_fqns[0]))
    } else {
        PhpType::union(
            narrowed_fqns
                .iter()
                .map(|n| PhpType::named(atom(n)))
                .collect(),
        )
    };
    let var_ctx = build_var_ctx(var_name, ctx, scope_resolver);
    ResolvedType::apply_narrowing(&mut results, |classes| {
        condition_facts::apply_instanceof_inclusion(&union_type, false, &var_ctx, classes)
    });
    // Instanceof guarantees non-null — strip bare `null` entries that were
    // preserved by `apply_narrowing`'s `None => true` rule.
    results.retain(|rt| !rt.type_string.is_null());
    // `apply_instanceof_inclusion` merging in an unrelated interface (the
    // branch this call site exists for) leaves both classes in `results` as
    // separate entries, which describe one value that is both at once —
    // recognisable by a class surviving that the check never named.  When
    // the inclusion instead *replaced* the subject's class (the checked
    // classes are the more specific ones), the result is those classes as
    // the check handed them over, and a `||` chain hands over
    // alternatives, not an intersection.
    let kept_unchecked_class = results.iter().any(|rt| {
        rt.class_info
            .as_ref()
            .is_some_and(|c| !narrowed_fqns.iter().any(|n| n == c.fqn()))
    });
    if intersected || kept_unchecked_class {
        ResolvedType::tag_as_intersection(&mut results);
    }
    results
}
