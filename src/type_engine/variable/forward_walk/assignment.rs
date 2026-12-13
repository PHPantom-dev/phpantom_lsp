use super::*;

use mago_span::HasSpan;

use crate::atom::{Atom, atom, bytes_to_str};
use crate::class_lookup::Fqn;
use crate::php_type::{LiteralValue, PhpType, TypeKind};
use crate::type_engine::type_ops::condition_facts;
use std::sync::Arc;

use crate::types::{ClassInfo, ResolvedType};

use super::super::array_shape_writes::ArrayWriteKey;
use super::scope_state::{RefTarget, is_aliasable_key};

use super::super::rhs_resolution::{
    ArithmeticOpKind, assignment_value, coalesce_assign_value, compound_assignment_result,
    infer_arithmetic_result_type,
};

/// Identifies which callee parameter a call argument fills.
///
/// Positional arguments bind by their ordinal position; named arguments
/// (`foo(callback: ...)`) bind by the declared parameter name and may
/// appear out of their natural position, so they must be resolved by
/// name rather than by their slot in the argument list.
pub(crate) enum ArgSelector {
    Position(usize),
    Name(String),
}

/// Process increment/decrement expressions (`$a++`, `++$a`, `$a--`, `--$a`).
///
/// For ints and floats the result is the operand plus or minus one, as
/// the binary operator computes it: a literal folds and a range shifts.
/// For numeric strings, the result becomes `int|float`.
/// For general strings, PHP increments alphabetically (a literal folds), while
/// decrementing a known non-numeric string is a no-op and stays exact.
/// Incrementing `null` produces `1`, while decrementing it leaves `null`
/// unchanged.
#[derive(Clone, Copy)]
pub(super) enum IncrementDecrementKind {
    Increment,
    Decrement,
}

pub(super) fn type_after_increment_decrement(
    ty: &PhpType,
    operation: IncrementDecrementKind,
) -> PhpType {
    // A value no path holds stays one after the step.
    if ty.is_never() {
        return ty.clone();
    }
    match ty.kind() {
        TypeKind::Union(members) => {
            let mut transformed = Vec::with_capacity(members.len());
            for member in members {
                let member = type_after_increment_decrement(member, operation);
                for alternative in member.union_members() {
                    if !transformed.iter().any(|existing| existing == alternative) {
                        transformed.push(alternative.clone());
                    }
                }
            }
            if transformed.is_empty() {
                ty.clone()
            } else {
                PhpType::union(transformed)
            }
        }
        TypeKind::Nullable(inner) => {
            let inner = type_after_increment_decrement(inner, operation);
            match operation {
                IncrementDecrementKind::Increment => {
                    let mut alternatives = vec![PhpType::int()];
                    for alternative in inner.union_members() {
                        if !alternatives.iter().any(|existing| existing == alternative) {
                            alternatives.push(alternative.clone());
                        }
                    }
                    if alternatives.len() == 1 {
                        alternatives.into_iter().next().unwrap()
                    } else {
                        PhpType::union(alternatives)
                    }
                }
                IncrementDecrementKind::Decrement => {
                    if matches!(inner.kind(), TypeKind::Union(_)) {
                        let mut alternatives: Vec<PhpType> =
                            inner.union_members().into_iter().cloned().collect();
                        alternatives.push(PhpType::null());
                        PhpType::union(alternatives)
                    } else {
                        PhpType::nullable(inner)
                    }
                }
            }
        }
        _ if ty.is_null() => match operation {
            IncrementDecrementKind::Increment => PhpType::literal_int("1"),
            IncrementDecrementKind::Decrement => PhpType::null(),
        },
        // A string holding an integer steps as that integer: `'123'` → `124`.
        TypeKind::Literal(value)
            if let Some(n) = value
                .exact_string_content()
                .and_then(|content| content.parse::<i64>().ok())
                && let Some(stepped) = match operation {
                    IncrementDecrementKind::Increment => n.checked_add(1),
                    IncrementDecrementKind::Decrement => n.checked_sub(1),
                } =>
        {
            PhpType::literal_int(stepped.to_string())
        }
        _ if ty.is_named_ci("numeric")
            || ty.is_named("number")
            || ty.is_named_ci("numeric-string")
            || ty.is_subtype_of(&PhpType::named(atom("numeric-string"))) =>
        {
            PhpType::union(vec![PhpType::int(), PhpType::float()])
        }
        // `$i++` on a number is `$i + 1`, so a literal folds and a range
        // shifts the same way the binary operator's would.
        _ if ty.is_int_subtype() || ty.is_float_subtype() => {
            let op = match operation {
                IncrementDecrementKind::Increment => ArithmeticOpKind::Addition,
                IncrementDecrementKind::Decrement => ArithmeticOpKind::Subtraction,
            };
            infer_arithmetic_result_type(
                &[ResolvedType::from_type_string(ty.clone())],
                &[ResolvedType::from_type_string(PhpType::literal_int("1"))],
                op,
            )
        }
        TypeKind::Literal(value) if matches!(&**value, LiteralValue::String(_)) => {
            let content = value.exact_string_content();
            match operation {
                // `'' ++` is `'1'` and `'' --` is `-1`.
                IncrementDecrementKind::Increment if content.as_deref() == Some("") => {
                    PhpType::literal_string_value("1")
                }
                IncrementDecrementKind::Decrement if content.as_deref() == Some("") => {
                    PhpType::literal_int("-1")
                }
                IncrementDecrementKind::Increment => content
                    .as_deref()
                    .and_then(
                        crate::type_engine::variable::string_func_rules::increment_string_operator,
                    )
                    .map_or_else(PhpType::string, PhpType::literal_string_value),
                IncrementDecrementKind::Decrement => ty.clone(),
            }
        }
        // A broad string may be numeric at runtime. PHP converts numeric
        // strings to int or float for both operators; non-numeric strings
        // remain strings (apart from the deprecated increment behaviour).
        _ if ty.is_string_subtype() => {
            PhpType::union(vec![PhpType::int(), PhpType::float(), PhpType::string()])
        }
        _ => ty.clone(),
    }
}

/// Get the byte offset of an expression (used for cursor comparisons).
pub(crate) fn stmt_offset(expr: &Expression<'_>) -> u32 {
    expr.span().start.offset
}

/// Result of [`try_process_inline_var_override`].
pub(crate) enum VarOverrideResult {
    /// No `@var` docblock found.
    None,
    /// A `@var Type $varName` block (with explicit variable name) was
    /// applied.  The caller should re-record the scope snapshot so that
    /// lookups within the same statement see the updated types.
    NamedVar,
    /// A `@var Type` block (without variable name) was applied to the
    /// assignment LHS.  The caller must NOT re-record the snapshot
    /// because the LHS variable should not be visible in the RHS.
    NoVar,
}

/// Extract the native type of an RHS expression using the current scope.
///
/// Used by [`try_process_inline_var_override`] to determine whether a
/// `@var` override should be blocked by a scalar native type.
///
/// This delegates to [`super::super::resolution::extract_native_type_from_rhs`]
/// via a `VarResolutionCtx` that has scope-based variable resolution.
/// That function already handles method calls, function calls, static
/// calls, casts, literals, and other patterns — including extracting
/// scalar return types from method signatures.
pub(crate) fn resolve_rhs_native_type(
    rhs: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx =
        ctx.var_ctx_for_with_scope("$__rhs_check", 0, &scope_resolver, Some(scope.proofs()));
    super::super::resolution::extract_native_type_from_rhs(rhs, &var_ctx)
}

/// Resolve a [`PhpType`] to a complete `Vec<ResolvedType>` with
/// `class_info` populated when possible.  Falls back to a
/// type-string-only entry for scalars and unresolvable types.
///
/// The type comes from a docblock the walker just read out of the source,
/// so its class names are still spelled the way the author wrote them.
/// They are qualified against the enclosing namespace first, matching how
/// PHP reads the same spelling and how the parser already resolved the
/// `@param`/`@return` tags these types get compared against.
pub(crate) fn resolve_type_to_resolved_types(
    php_type: &PhpType,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    ctx.resolved_types_for(resolve_var_docblock_type(php_type, ctx))
}

/// The class names of a `@var` type read out of the source, qualified as
/// [`resolve_type_to_resolved_types`] does.
pub(crate) fn resolve_var_docblock_type(php_type: &PhpType, ctx: &ForwardWalkCtx<'_>) -> PhpType {
    // The declaration's templates are marked before names are qualified,
    // while `T` is still spelled the way the `@template` tag spells it.
    // Templates go first, as the nearer declaration shadows a class alias.
    let marked = ctx
        .template_markers
        .as_ref()
        .map(|m| php_type.substitute(m));
    let marked = marked.as_ref().unwrap_or(php_type);
    let resolved = ctx
        .written_names()
        .resolve_type_expanding_aliases(marked, &ctx.current_class.fqn());
    // `Collection|Item[]` is a `Collection` of `Item` when the class is
    // `Traversable`, as in a `@param` or `@property` tag.
    let resolved = if crate::docblock::pairs_element_array_with_class(&resolved) {
        crate::type_engine::type_ops::docblock_narrowing::read_with_class_hierarchy(
            &resolved,
            &PhpType::mixed(),
            &|_| false,
            ctx.file.class_loader,
        )
        .unwrap_or(resolved)
    } else {
        resolved
    };
    if !resolved.needs_constant_evaluation() {
        return resolved;
    }
    crate::type_engine::call_resolution::evaluate_constant_operands(
        &resolved,
        &ctx.as_resolution_ctx(),
    )
    .unwrap_or(resolved)
}

/// Process assignment expressions, updating the scope.
pub(crate) fn process_assignment_expr<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // `($a = expr);` is a parenthesized assignment statement — written by
    // hand, or produced by the Blade preprocessor for `@php($a = expr)`.
    if let Expression::Assignment(assignment) = crate::parser::unwrap_parens(expr) {
        // An assignment buried in the value runs before the target here is
        // written, and the rest of the value reads what it wrote:
        // `$ok = ($x = $map[$key])->truthy();`.  A right-hand side that
        // *is* an assignment is left to the chain handling below, which
        // knows shapes (destructuring, indexed writes) this does not.
        let mut expr_types = if matches!(
            crate::parser::unwrap_parens(assignment.rhs),
            Expression::Assignment(_)
        ) {
            ExprTypes::default()
        } else {
            process_expr(assignment.rhs, scope, ctx)
        };

        if let Some(name) = variable_variable_write_target(assignment.lhs) {
            if matches!(
                crate::parser::unwrap_parens(assignment.rhs),
                Expression::Assignment(_)
            ) {
                process_assignment_expr(assignment.rhs, scope, ctx);
            }
            widen_variable_variable_write(name, scope);
            return;
        }

        if !assignment.operator.is_assign() {
            // Compound assignment: $x op= expr.
            // The type depends on the operator.
            process_compound_assignment(assignment, scope, ctx);
            walk_array_write_keys(assignment.lhs, scope, ctx);
            return;
        }

        // Chain assignments: `$a = $b = expr` — the RHS is itself an
        // assignment expression, possibly parenthesized (`$a = ($b =
        // expr)`).  Process it first so that the inner variable (`$b`)
        // gets its type before we resolve the outer one.
        if matches!(
            crate::parser::unwrap_parens(assignment.rhs),
            Expression::Assignment(_)
        ) {
            process_assignment_expr(assignment.rhs, scope, ctx);
            let value = assignment_value_after_write(assignment.rhs, scope, ctx);
            expr_types.insert(crate::parser::unwrap_parens(assignment.rhs), value);
        }

        // Reference assignment: `$r = &$a;` / `$e = &$b['k'];`
        if let Expression::Variable(Variable::Direct(dv)) = assignment.lhs
            && let Expression::UnaryPrefix(prefix) = crate::parser::unwrap_parens(assignment.rhs)
            && matches!(prefix.operator, UnaryPrefixOperator::Reference(_))
            && process_reference_assignment(bytes_to_str(dv.name), prefix.operand, scope, ctx)
        {
            return;
        }

        // Array destructuring: `[$a, $b] = …` / `list($a, $b) = …`
        if matches!(assignment.lhs, Expression::Array(_) | Expression::List(_)) {
            process_destructuring_assignment(assignment, scope, ctx);
            return;
        }

        // Array key assignment: `$var['key'] = expr;`
        if let Expression::ArrayAccess(array_access) = assignment.lhs {
            process_array_key_assignment(array_access, assignment, scope, ctx, Some(&expr_types));
            walk_array_write_keys(assignment.lhs, scope, ctx);
            return;
        }

        // Array push: `$var[] = expr;` and `$var['a'][$i][] = expr;`
        if let Expression::ArrayAppend(array_append) = assignment.lhs {
            process_array_append(array_append, assignment, scope, ctx, Some(&expr_types));
            walk_array_write_keys(assignment.lhs, scope, ctx);
            return;
        }

        // Property assignment: `$var->prop = expr;` (and null-safe
        // `$var?->prop = expr;`).  Record the assigned type under the
        // property-path key (e.g. `$settings->cache`) so that a later
        // read of that path resolves through the assignment rather than
        // the declaring class's declared property hints.  This is what
        // lets nested object property chains resolve, most notably on
        // `stdClass` which has no declared properties:
        //
        //     $s = new stdClass();
        //     $s->cache = new stdClass();
        //     $s->cache->ttl = 1;   // `$s->cache` now resolves to stdClass
        //
        // The key contains `->`, so it is treated as a synthetic
        // narrowing entry and stripped at loop boundaries — matching the
        // conservative behaviour of condition-based property narrowing.
        // A static property (`self::$repo = …`) is recorded the same way:
        // it is a member path with a declared type, and the lazy-init
        // idiom writes it in exactly the shape this branch handles.
        if matches!(
            assignment.lhs,
            Expression::Access(
                Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_)
            )
        ) {
            // Skip when the cursor is inside the RHS so that lookups
            // within the RHS see the pre-assignment state.
            let rhs_span = assignment.rhs.span();
            if ctx.cursor_offset >= rhs_span.start.offset
                && ctx.cursor_offset <= rhs_span.end.offset
            {
                return;
            }
            process_property_assignment(assignment, scope, ctx, Some(&expr_types));
            return;
        }

        // Simple variable assignment: `$var = expr;`
        let lhs_name = match assignment.lhs {
            Expression::Variable(Variable::Direct(dv)) => bytes_to_str(dv.name).to_string(),
            _ => return,
        };

        // When the cursor is inside the RHS of this assignment, skip
        // storing the new type so that variable lookups within the RHS
        // see the pre-assignment type.  E.g. in `$request = new Bar(
        // name: $request->)`, the cursor on `$request->` should see
        // the old `Foo` type, not the new `Bar` type.
        let rhs_span = assignment.rhs.span();
        let cursor_in_rhs =
            ctx.cursor_offset >= rhs_span.start.offset && ctx.cursor_offset <= rhs_span.end.offset;
        if cursor_in_rhs {
            return;
        }

        let rhs_types = resolve_rhs_with_types(assignment.rhs, scope, ctx, Some(&expr_types));
        // `$show = $limit !== null && …` makes `$show` stand for what the
        // expression proves, read off the scope the value was computed in.
        let mut condition_proofs =
            condition_implications(&lhs_name, assignment.rhs, &rhs_types, scope, ctx);
        // `$count = count($list)` makes `$count` stand for whether `$list`
        // is empty.
        condition_proofs.extend(length_implications(&lhs_name, assignment.rhs, scope, ctx));
        // `$name = $input ?? ''` makes `$name` stand for `$input` wherever
        // it is not the fallback.
        condition_proofs.extend(coalesce_fallback_implications(
            &lhs_name,
            assignment.rhs,
            scope,
            ctx,
        ));
        // `$case = $parent` copies the value, so until either is written
        // again a check that rules an alternative out of one rules it out
        // of the other.
        let copied = match crate::parser::unwrap_parens(assignment.rhs) {
            Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name)),
            _ => None,
        }
        .filter(|source| *source != lhs_name && *source != "$this");
        let ternary_proofs = ternary_arm_implications(&lhs_name, assignment.rhs, scope, ctx);
        // `$write = function () use (&$out) { … };` — remember which
        // closure `$write` holds, so `$write();` can run its body.  Read
        // before the write: `use ($write)` copies the old value.
        let held_closure = match crate::parser::unwrap_parens(assignment.rhs) {
            Expression::Closure(closure) => held_closure_of(closure, scope),
            _ => None,
        };
        // Reassigning the variable replaces its object identity, so any
        // property/array-access key rooted at it (seeded by an earlier
        // assignment or condition narrowing) is now stale.  Drop them
        // after resolving the RHS, so `$x = $x->foo` still reads the old
        // key while resolving.
        scope.invalidate_dependent_keys(&lhs_name);
        scope.invalidate_proofs(&lhs_name);
        // A new array leaves the elements bound out of the old one behind.
        scope.detach_bound_elements(&lhs_name);
        // `$cb = function () { $this->stop(); };` — work out now what
        // invoking this closure does to its captures, so a later
        // `call_user_func($cb)` can apply it without the closure's body in
        // view.  `invalidate_proofs` above already dropped whatever was
        // recorded for a closure `$cb` held before this assignment.
        if let Expression::Closure(closure) = crate::parser::unwrap_parens(assignment.rhs) {
            let effects = closure_literal_capture_effects(closure, scope, ctx);
            scope.set_closure_capture_effects(&lhs_name, effects);
        }
        record_assigned_value(&lhs_name, assignment.rhs, rhs_types, scope);
        link_assigned_object(&lhs_name, assignment.rhs, scope);
        if let Some(held) = held_closure {
            scope.set_held_closure(&lhs_name, held);
        }
        bind_array_literal_references(&lhs_name, assignment.rhs, scope, ctx);
        // `$isHtml = $raw instanceof HtmlString` makes `$isHtml` stand
        // for the check, so testing it later narrows `$raw`.
        record_assertion_variable(&lhs_name, assignment.rhs, scope, ctx);
        if !condition_proofs.is_empty() {
            scope
                .implied_narrowings
                .update(atom(&lhs_name), |proofs| proofs.extend(condition_proofs));
        }
        if let Some(source) = copied {
            let alternatives = copy_alternatives(scope.get(&lhs_name));
            if !alternatives.is_empty() {
                for (holder, key) in [(lhs_name.as_str(), source), (source, lhs_name.as_str())] {
                    let proofs: Vec<ImpliedNarrowing> = alternatives
                        .iter()
                        .map(|alternative| ImpliedNarrowing {
                            trigger: ProofTrigger::Within(vec![alternative.clone()]),
                            key: atom(key),
                            types: vec![alternative.clone()],
                        })
                        .collect();
                    scope
                        .implied_narrowings
                        .update(atom(holder), |held| held.extend(proofs));
                }
            }
        }
        if let Some((implied, non_null)) = ternary_proofs {
            if !implied.is_empty() {
                scope
                    .implied_narrowings
                    .update(atom(&lhs_name), |proofs| proofs.extend(implied));
            }
            if !non_null.is_empty() {
                scope
                    .non_null_implications
                    .update(atom(&lhs_name), |keys| keys.extend(non_null));
            }
        }
        // `$period = $agreement?->latestPeriod()` makes `$period`'s null
        // stand for `$agreement`'s, so ruling out one rules out the other.
        record_nullsafe_origin(&lhs_name, assignment.rhs, scope);
        // `$ok = preg_match('/…/', $s, $m)` makes `$ok` stand for the
        // match's outcome, so testing it later narrows `$m`.
        record_preg_outcome(&lhs_name, assignment.rhs, scope, ctx);
    } else {
        // The expression assigns nothing at its root but may still assign
        // inside itself: `return ($x = $map[$key])->truthy();`.
        process_expr(expr, scope, ctx);
    }
}

/// Record that `$lhs = rhs` left `lhs` holding the object a variable or a
/// property path in `rhs` holds, so a write through either reaches the
/// other (see [`ScopeState::link_object_alias`]).
///
/// An arm of a ternary or a `??` may be the value or may not, so it is
/// linked as uncertain.  A `clone`, a call, or a `new` makes or fetches an
/// object no tracked name is known to hold, and nothing is linked.
fn link_assigned_object(lhs: &str, rhs: &Expression<'_>, scope: &mut ScopeState) {
    fn sources(expr: &Expression<'_>, certain: bool, out: &mut Vec<(String, bool)>) {
        match crate::parser::unwrap_parens(expr) {
            Expression::Conditional(conditional) => {
                sources(
                    conditional.then.unwrap_or(conditional.condition),
                    false,
                    out,
                );
                sources(conditional.r#else, false, out);
            }
            Expression::Binary(binary) if binary.operator.is_null_coalesce() => {
                sources(binary.lhs, false, out);
                sources(binary.rhs, false, out);
            }
            expr => {
                if let Some(key) = condition_facts::expr_to_subject_key(expr)
                    && is_aliasable_key(&key)
                {
                    out.push((key, certain));
                }
            }
        }
    }
    let mut found = Vec::new();
    sources(rhs, true, &mut found);
    if found.is_empty() {
        return;
    }
    // A value that cannot be an object is copied, not shared.
    let types = scope.get(lhs);
    if !types.is_empty()
        && !types.iter().any(|rt| {
            rt.type_string
                .union_members()
                .iter()
                .any(|member| member.is_object_like() || member.is_mixed())
        })
    {
        return;
    }
    for (key, certain) in found {
        // `$a = $a->next` reads the object `$a` held before the write.
        if key != lhs && !condition_facts::key_reads_variable(&key, lhs) {
            scope.link_object_alias(lhs, &key, certain);
        }
    }
}

/// Record a property assignment, `$var->prop = expr` (also through `?->`,
/// and a static property), once its value has been walked.  `expr_types`
/// holds what the walk recorded for sub-expressions that wrote.
pub(crate) fn process_property_assignment(
    assignment: &Assignment<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    expr_types: Option<&ExprTypes>,
) {
    if property_write_dispatches_to_magic_set(assignment.lhs, scope, ctx) {
        record_property_write(assignment.lhs, Vec::new(), scope, ctx);
        return;
    }
    let mut rhs_types = resolve_rhs_with_types(assignment.rhs, scope, ctx, expr_types);
    adopt_declared_type_args(assignment.lhs, assignment.rhs, &mut rhs_types, scope, ctx);
    record_property_write(assignment.lhs, rhs_types, scope, ctx);
}

/// Record that the property `target` (`$this->foo`, `$o?->bar`,
/// `self::$baz`) now holds `types`, whatever wrote it: an assignment, a
/// destructuring, or a `foreach` binding it to each element in turn.
///
/// A later read of the path resolves through what was written rather than
/// through the declaring class's declared type.  An empty `types` means the
/// written value is unknown, which leaves the path to its declared type.
pub(crate) fn record_property_write(
    target: &Expression<'_>,
    types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Some(key) = condition_facts::expr_to_subject_key(target) else {
        return;
    };
    record_property_write_at(&key, target, types, scope, ctx);
    propagate_property_write(&key, scope, ctx);
}

/// Carry the write just recorded under the property path `key` to the
/// same property read through every other name holding the object.
///
/// `$c = $a; $c->v = null;` leaves `$a->v` null too.  A name that only
/// may hold the object (`$c = $x ? $a : new C()`) may or may not see the
/// write, so its property goes back to what its declaration promises.
pub(super) fn propagate_property_write(
    key: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if scope.object_aliases.is_none() {
        return;
    }
    let aliases = scope.object_aliases_of(key);
    if aliases.is_empty() {
        return;
    }
    let written = scope.contains(key).then(|| scope.get(key).to_vec());
    for (alias, certain) in aliases {
        scope.invalidate_dependent_keys(&alias);
        scope.invalidate_proofs(&alias);
        let types = match &written {
            Some(types) if certain => types.clone(),
            _ => super::cond_narrowing::declared_key_type(&alias, scope, ctx),
        };
        if types.is_empty() {
            scope.remove(&alias);
        } else {
            scope.set(&alias, types);
        }
    }
}

/// [`record_property_write`] for the path `key` that `target` spells.
fn record_property_write_at(
    key: &str,
    target: &Expression<'_>,
    types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let key = key.to_string();
    // A write that dispatches to `__set` is opaque: the magic setter may
    // transform, reroute, or drop the value, and a later read goes through
    // `__get`, which decides what comes back.  Drop whatever was known
    // about the path instead of recording the written type.
    if property_write_dispatches_to_magic_set(target, scope, ctx) {
        scope.remove(&key);
        scope.invalidate_dependent_keys(&key);
        return;
    }
    let declaration = written_property_declaration(target, scope, ctx);
    // A hook runs on every read, so what was written says nothing about
    // what the next read returns.
    if declaration.as_ref().is_some_and(|p| p.has_hooks) {
        scope.remove(&key);
        scope.invalidate_dependent_keys(&key);
        return;
    }
    let types = match declaration.and_then(|p| p.native_type_hint.clone()) {
        Some(native) if !types.is_empty() && !native.contains_self_ref() => {
            match stored_property_types(types, &native, ctx) {
                Some(stored) => stored,
                // PHP rejects the value, so no read follows the write.  The
                // rest of the scope stays reachable: only the property
                // holds nothing.
                None => {
                    scope.invalidate_proofs(&key);
                    scope.set(&key, vec![ResolvedType::from_type_string(PhpType::never())]);
                    return;
                }
            }
        }
        _ => types,
    };
    if types.is_empty() {
        // Unlike a plain variable (`set_unknown`), a property's correct
        // fallback is its *declared* type, not "unknown", so drop the key
        // entirely rather than blanking it — a blank entry would leave the
        // pre-write `instanceof` narrowing looking current instead of
        // falling through to the declared type.
        scope.remove(&key);
    } else {
        scope.invalidate_proofs(&key);
        scope.set(&key, types);
    }
}

/// The declaration of the property `target` writes, when the class it is
/// written on can be found.
fn written_property_declaration(
    target: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Arc<crate::types::PropertyInfo>> {
    let (owners, name): (Vec<Arc<crate::types::ClassInfo>>, &str) = match target {
        Expression::Access(Access::Property(PropertyAccess {
            object, property, ..
        }))
        | Expression::Access(Access::NullSafeProperty(NullSafePropertyAccess {
            object,
            property,
            ..
        })) => {
            let ClassLikeMemberSelector::Identifier(ident) = property else {
                return None;
            };
            let owners = match object {
                Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this" => {
                    (ctx.file.class_loader)(Fqn::new(&ctx.current_class.fqn()))
                        .into_iter()
                        .collect()
                }
                _ => ResolvedType::into_arced_classes(resolve_rhs_with_scope(object, scope, ctx)),
            };
            (owners, bytes_to_str(ident.value))
        }
        Expression::Access(Access::StaticProperty(sp)) => {
            let Variable::Direct(dv) = &sp.property else {
                return None;
            };
            let owner = ctx.written_names().static_receiver_class(sp.class)?;
            (vec![owner], bytes_to_str(dv.name).trim_start_matches('$'))
        }
        _ => return None,
    };
    owners.iter().find_map(|owner| {
        if let Some(found) = owner.properties.iter().find(|p| p.name == name) {
            return Some(Arc::clone(found));
        }
        let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
            owner,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        );
        merged
            .properties
            .iter()
            .find(|p| p.name == name)
            .map(Arc::clone)
    })
}

/// What a property natively typed `native` holds once `types` are written
/// to it.
///
/// PHP converts the value to the property's type the way it converts an
/// argument: an `int` written to a `float` property is stored as a float,
/// and without `strict_types` a scalar becomes whichever scalar the
/// property declares (a numeric string an `int`, a `bool` `0` or `1`, a
/// `Stringable` object its string).  What the native type holds of the
/// converted values is what a later read sees.  A value it cannot hold
/// makes the write throw, so it is not stored at all, and `None` means no
/// value of `types` can be stored.
fn stored_property_types(
    types: Vec<ResolvedType>,
    native: &PhpType,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if native.is_mixed() || types.iter().all(|rt| holds_value(native, &rt.type_string)) {
        return Some(types);
    }
    let strict = crate::text_scan::declares_strict_types(ctx.file.content);
    let admits = |name: &str| {
        native.union_members().into_iter().any(|m| match m.kind() {
            TypeKind::Nullable(inner) => inner.is_named(name),
            _ => m.is_named(name),
        })
    };
    let mut stored: Vec<ResolvedType> = Vec::with_capacity(types.len());
    // Whether every value left out was one PHP certainly refuses, rather
    // than one this could not judge.
    let mut certainly_refused = true;
    for rt in types {
        if holds_value(native, &rt.type_string) {
            stored.push(rt);
            continue;
        }
        if let Some(cls) = &rt.class_info {
            // An object is not converted, except to the string a
            // `Stringable` one gives without `strict_types`.  One the
            // native type names a class for is left to the class
            // hierarchy, which the type alone cannot see.
            let holds_objects = native
                .union_members()
                .iter()
                .any(|m| m.is_object_like() || m.is_named("object"));
            if holds_objects {
                stored.push(rt);
            } else if !strict && admits("string") && cls.get_method("__toString").is_some() {
                use crate::type_engine::variable::rhs_resolution::{CastKind, cast_result_type};
                let converted = cast_result_type(
                    CastKind::String,
                    vec![rt],
                    ctx.file.class_loader,
                    ctx.resolved_class_cache,
                );
                stored.push(ResolvedType::from_type_string(converted));
            }
            continue;
        }
        if rt.type_string.is_mixed() {
            certainly_refused = false;
        }
        let members: Vec<PhpType> = rt
            .type_string
            .union_members()
            .into_iter()
            .flat_map(|member| match member.kind() {
                TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
                _ => vec![member.clone()],
            })
            .collect();
        certainly_refused &= members.iter().all(|member| {
            member.is_int_subtype()
                || member.is_float_subtype()
                || member.is_string_subtype()
                || member.is_bool()
                || member.is_true()
                || member.is_false()
                || member.is_null()
                || member.is_array_like()
        });
        let kept: Vec<PhpType> = members
            .iter()
            .flat_map(|member| stored_values(member, native, strict, ctx))
            .collect();
        if !kept.is_empty() {
            stored.push(ResolvedType::from_type_string(
                PhpType::join_runtime_value_types(kept),
            ));
        }
    }
    if stored.is_empty() && certainly_refused {
        return None;
    }
    Some(stored)
}

/// What a property natively typed `native` holds when `member`, one
/// alternative of the written value, is written to it.
fn stored_values(
    member: &PhpType,
    native: &PhpType,
    strict: bool,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<PhpType> {
    use crate::type_engine::variable::rhs_resolution::{CastKind, cast_result_type};

    if holds_value(native, member) {
        return vec![member.clone()];
    }
    // A `mixed` that rules values out leaves the native alternatives that
    // are not among them: `mixed~null` written to a `?array` is an `array`.
    if let Some(removed) = member.subtracted_part() {
        return native
            .union_members()
            .into_iter()
            .flat_map(|m| match m.kind() {
                TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
                _ => vec![m.clone()],
            })
            .filter(|m| !m.is_subtype_of(removed))
            .collect();
    }
    if member.is_mixed() || native.is_subtype_of(member) {
        return vec![native.clone()];
    }
    // A type the native type names a class for may still hold it; only the
    // class hierarchy can tell.
    if member.is_object_like() && !member.is_named("object") {
        return vec![member.clone()];
    }
    if member.is_callable() {
        let mut parts = Vec::new();
        if native.union_members().iter().any(|m| m.is_string_subtype()) {
            parts.push(PhpType::named(atom("callable-string")));
        }
        if native.union_members().iter().any(|m| m.is_array_like()) {
            parts.push(PhpType::array());
        }
        return parts;
    }
    let is_int = member.is_int_subtype();
    let is_float = member.is_float_subtype();
    let is_string = member.is_string_subtype();
    let is_bool = member.is_bool() || member.is_true() || member.is_false();
    let mut targets: Vec<CastKind> = Vec::new();
    if is_int {
        targets.push(CastKind::Float);
    }
    if !strict {
        // A string becomes a number only when it is numeric, and a
        // literal says whether it is.
        let numeric = member
            .as_literal()
            .is_none_or(|literal| literal.is_numeric_string() || !is_string);
        if is_float || (is_string && numeric) || is_bool {
            targets.push(CastKind::Int);
        }
        if (is_string && numeric) || is_bool {
            targets.push(CastKind::Float);
        }
        if is_int || is_float || is_bool {
            targets.push(CastKind::String);
        }
        if is_int || is_float || is_string {
            targets.push(CastKind::Bool);
        }
    }
    let mut stored = Vec::new();
    for kind in targets {
        let converted = cast_result_type(
            kind,
            vec![ResolvedType::from_type_string(member.clone())],
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        );
        for value in converted.union_members() {
            if holds_value(native, value) && !stored.contains(value) {
                stored.push(value.clone());
            }
        }
    }
    stored
}

/// Whether every value of `ty` is one a property natively typed `native`
/// stores as it is.
///
/// A scalar has to be one of the native type's values: PHP accepts an
/// `int` where a `float` is declared, but stores it converted.  Anything
/// else is judged by the subtype rules.
fn holds_value(native: &PhpType, ty: &PhpType) -> bool {
    let natives: Vec<PhpType> = native
        .union_members()
        .into_iter()
        .flat_map(|n| match n.kind() {
            TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
            _ => vec![n.clone()],
        })
        .collect();
    ty.union_members().into_iter().all(|member| {
        let scalar = member.is_int_subtype()
            || member.is_float_subtype()
            || member.is_string_subtype()
            || member.is_bool()
            || member.is_true()
            || member.is_false()
            || member.is_null();
        if scalar {
            natives.iter().any(|n| {
                n.is_mixed()
                    || (member.is_null() && n.is_null())
                    || crate::php_type::is_runtime_value_subtype(member, n)
            })
        } else {
            member.is_subtype_of(native)
        }
    })
}

/// Whether `expr` writes a property: `$o->p`, `$o?->p` or `C::$p`.
pub(crate) fn is_property_target(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_)
        )
    )
}

/// The alternatives a copied value may be, each on its own, when there are
/// a few of them to tell apart: the entries of a value spelled as several,
/// and the members of an entry that is a union.
fn copy_alternatives(types: &[ResolvedType]) -> Vec<ResolvedType> {
    // Past this many, a check rarely rules out one alternative alone.
    const MAX_ALTERNATIVES: usize = 8;
    let mut alternatives: Vec<ResolvedType> = Vec::new();
    for rt in types {
        let members: Vec<PhpType> = rt
            .type_string
            .union_members()
            .into_iter()
            .flat_map(|member| match member.kind() {
                TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
                _ => vec![member.clone()],
            })
            .collect();
        if members.len() == 1 {
            alternatives.push(rt.clone());
        } else {
            alternatives.extend(members.into_iter().map(ResolvedType::from_type_string));
        }
        if alternatives.len() > MAX_ALTERNATIVES {
            return Vec::new();
        }
    }
    if alternatives.len() < 2 {
        return Vec::new();
    }
    alternatives
}

/// What `$x = C ? A : B` proves about the condition's subjects once `$x`
/// is later shown to hold one arm's value.
///
/// Only one arm runs, so the assignment is the same as writing `$x` in
/// each branch of an `if`/`else` on `C`, and the join of those two
/// branches is what learns the proofs:
///
/// ```php
/// $problems = $importer instanceof Sheet ? $importer->getProblems() : [];
/// if ($problems !== []) { /* $importer is a Sheet here */ }
/// ```
///
/// Returns the implied narrowings and non-null implications the join
/// recorded for `lhs_name`, or `None` when `rhs` is not a full ternary or
/// either arm is unreachable or untyped.
fn ternary_arm_implications<'b>(
    lhs_name: &str,
    rhs: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<(Vec<ImpliedNarrowing>, Vec<Atom>)> {
    let Expression::Conditional(conditional) = crate::parser::unwrap_parens(rhs) else {
        return None;
    };
    let then_expr = conditional.then?;
    let mut before = scope.clone();
    let condition = process_condition(conditional.condition, &mut before, ctx);
    let arm = |arm_scope: &ScopeState, expr: &'b Expression<'b>| {
        if arm_scope.unreachable {
            return None;
        }
        let types = resolve_rhs_with_types(expr, arm_scope, ctx, None);
        if types.is_empty() {
            return None;
        }
        let coalesced = coalesce_fallback_implications(lhs_name, expr, arm_scope, ctx);
        let mut arm_scope = arm_scope.clone();
        arm_scope.invalidate_dependent_keys(lhs_name);
        arm_scope.invalidate_proofs(lhs_name);
        arm_scope.set(lhs_name, types);
        if !coalesced.is_empty() {
            arm_scope
                .implied_narrowings
                .update(atom(lhs_name), |proofs| proofs.extend(coalesced));
        }
        Some(arm_scope)
    };
    let mut joined = arm(condition.truthy(ctx), then_expr)?;
    let else_scope = arm(condition.falsey(ctx), conditional.r#else)?;
    joined.merge_branch(&else_scope);
    let key = atom(lhs_name);
    let implied = joined
        .implied_narrowings
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let non_null = joined
        .non_null_implications
        .get(&key)
        .cloned()
        .unwrap_or_default();
    Some((implied, non_null))
}

/// Bind `lhs` to what `target` names, as `$lhs = &target;` does: the two
/// share one value from here on, so a later write to either reaches the
/// other.
///
/// Returns `false` for a target the walker does not follow (a property, a
/// call's result), leaving the caller to store the value as a plain
/// assignment would.  `lhs` is unbound from whatever it shared a value
/// with before either way.
fn process_reference_assignment<'b>(
    lhs: &str,
    target: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let target = crate::parser::unwrap_parens(target);
    let span = target.span();
    if ctx.cursor_offset >= span.start.offset && ctx.cursor_offset <= span.end.offset {
        return true;
    }
    scope.unbind_reference(&atom(lhs));
    let (types, bound) = match target {
        Expression::Variable(Variable::Direct(dv)) => {
            let name = bytes_to_str(dv.name);
            if name == lhs || name == "$this" {
                return false;
            }
            // Taking a reference to a variable that does not exist yet
            // creates it, holding `null`.
            if !scope.contains(name) {
                scope.set(name, vec![ResolvedType::from_type_string(PhpType::null())]);
            }
            (scope.get(name).to_vec(), Some(RefTarget::Var(atom(name))))
        }
        Expression::ArrayAccess(access) => {
            let Some((base, chain)) =
                super::super::array_shape_writes::extract_nested_array_access_chain(access)
            else {
                return false;
            };
            if condition_facts::is_member_path_key(&base) {
                return false;
            }
            let keys = super::array_assignment::array_write_keys(&chain, &[], scope, ctx);
            let mut element = resolve_rhs_with_scope(target, scope, ctx);
            // Taking a reference to a missing element creates it, holding
            // `null`.  Only a literal key says which entry that is; a
            // dynamic one may well name an element the array has.
            let literal = keys.iter().all(|key| key.literal().is_some());
            if literal && element_missing(scope.get(&base), scope.contains(&base), &keys) {
                ResolvedType::extend_unique(
                    &mut element,
                    vec![ResolvedType::from_type_string(PhpType::null())],
                );
                super::array_assignment::process_array_key_write(
                    access,
                    element.clone(),
                    scope,
                    ctx,
                );
            }
            // `$node = &$node['children'][$k]` walks a reference down into
            // the array it named: the array it leaves is no longer
            // reachable through any name the walker tracks.
            let bound = (base != lhs).then(|| RefTarget::Element {
                base: atom(&base),
                keys,
                subject: condition_facts::expr_to_subject_key(target).map(|key| atom(&key)),
            });
            (element, bound)
        }
        // `$r = &$obj->prop` / `$r = &self::$prop` binds `$r` to the
        // property-path key a write to the property records.  A property
        // reached through `__get` has no storage to share.
        Expression::Access(Access::Property(_) | Access::StaticProperty(_)) => {
            let Some(key) = condition_facts::expr_to_subject_key(target) else {
                return false;
            };
            if property_write_dispatches_to_magic_set(target, scope, ctx) {
                return false;
            }
            let types = resolve_rhs_with_scope(target, scope, ctx);
            // `$o = &$o->next` walks the reference down into the object it
            // named: the property it leaves is no longer reachable through
            // any name the walker tracks.
            let bound = (!condition_facts::key_reads_variable(&key, lhs))
                .then(|| RefTarget::Var(atom(&key)));
            (types, bound)
        }
        _ => return false,
    };
    scope.invalidate_dependent_keys(lhs);
    scope.invalidate_proofs(lhs);
    scope.detach_bound_elements(lhs);
    if types.is_empty() {
        scope.set_untyped(lhs);
    } else {
        scope.set(lhs, types);
    }
    if let Some(bound) = bound {
        scope.bind_reference(lhs, bound);
    }
    true
}

/// Bind each variable the array literal `rhs` takes by reference
/// (`$b = [&$a, 'k' => [&$c]]`) to the element of `lhs` it became, so that
/// a write to either reaches the other, as `$a = &$b[0]` would.
///
/// An element lands on the key PHP gives it: the one written, or the next
/// free integer key.  Once a runtime key leaves that open (`[$i => 'x',
/// &$a]` may put `$a` at any index), the variable is bound to whichever
/// element it is, which a read sees as any of them.
fn bind_array_literal_references<'b>(
    lhs: &str,
    rhs: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    fn elements_of<'b>(expr: &'b Expression<'b>) -> Option<&'b [ArrayElement<'b>]> {
        match crate::parser::unwrap_parens(expr) {
            Expression::Array(array) => Some(array.elements.as_slice()),
            Expression::LegacyArray(array) => Some(array.elements.as_slice()),
            _ => None,
        }
    }
    fn takes_reference(elements: &[ArrayElement<'_>]) -> bool {
        elements.iter().any(|element| {
            let value = match element {
                ArrayElement::KeyValue(kv) => kv.value,
                ArrayElement::Value(v) => v.value,
                ArrayElement::Variadic(spread) => {
                    return elements_of(spread.value).is_some_and(takes_reference);
                }
                ArrayElement::Missing(_) => return false,
            };
            matches!(value, Expression::UnaryPrefix(prefix)
                if matches!(prefix.operator, UnaryPrefixOperator::Reference(_)))
                || elements_of(value).is_some_and(takes_reference)
        })
    }
    /// `next_index` is the integer key the next unkeyed element takes,
    /// while known.  The elements of a spread literal (`[...[&$a], &$b]`)
    /// are bound as they land in the outer one: `spread` renumbers their
    /// integer keys onto its end, and keeps their string keys.
    fn bind<'b>(
        lhs: &str,
        elements: &'b [ArrayElement<'b>],
        prefix: &[ArrayWriteKey],
        next_index: &mut Option<i64>,
        spread: bool,
        scope: &mut ScopeState,
        ctx: &ForwardWalkCtx<'_>,
    ) {
        let runtime_key = |key_type: PhpType| ArrayWriteKey::Keyed {
            key_type,
            slot: None,
            existing: true,
            built: false,
        };
        let int_key = |index: i64| ArrayWriteKey::Keyed {
            key_type: PhpType::literal_int(index.to_string()),
            slot: usize::try_from(index).ok(),
            existing: true,
            built: false,
        };
        let positional = |next_index: &mut Option<i64>| match *next_index {
            Some(index) => {
                *next_index = index.checked_add(1);
                int_key(index)
            }
            None => runtime_key(PhpType::int()),
        };
        for element in elements {
            let (key, value) = match element {
                ArrayElement::KeyValue(kv) => {
                    let key =
                        match super::super::array_shape_writes::extract_array_key_for_shape(kv.key)
                        {
                            Some(key) => ArrayWriteKey::Shape(key),
                            None => {
                                let resolved = resolve_rhs_with_scope(kv.key, scope, ctx);
                                let key_type =
                                    super::super::array_shape_writes::infer_array_key_type(
                                        kv.key, &resolved,
                                    );
                                match super::super::array_shape_writes::literal_write_key(&key_type)
                                {
                                    Some(Ok(key)) => ArrayWriteKey::Shape(key),
                                    Some(Err(index)) => int_key(index as i64),
                                    None => {
                                        // A key that may be an integer moves
                                        // the next free one to who knows where.
                                        if !key_type.union_members().iter().all(|member| {
                                            member.as_literal().is_some_and(|literal| {
                                                literal.string_content().is_some_and(|key| {
                                                    !crate::php_type::is_decimal_int_array_key(&key)
                                                })
                                            })
                                        }) {
                                            *next_index = None;
                                        }
                                        runtime_key(key_type)
                                    }
                                }
                            }
                        };
                    let string_key = match &key {
                        ArrayWriteKey::Shape(key) => {
                            crate::php_type::canonical_int_key(key).is_none()
                        }
                        _ => false,
                    };
                    let key = if spread && !string_key {
                        // A key that may be a string may or may not be
                        // renumbered, which leaves the next one unknown.
                        if !matches!(&key, ArrayWriteKey::Keyed { slot: Some(_), .. }) {
                            *next_index = None;
                        }
                        positional(next_index)
                    } else {
                        if let ArrayWriteKey::Keyed {
                            slot: Some(index), ..
                        } = &key
                        {
                            // Past `PHP_INT_MAX` no element can be appended.
                            *next_index = next_index
                                .zip((*index as i64).checked_add(1))
                                .map(|(next, after)| next.max(after));
                        }
                        key
                    };
                    (key, kv.value)
                }
                ArrayElement::Value(v) => (positional(next_index), v.value),
                ArrayElement::Variadic(spread_element) => {
                    if let Some(nested) = elements_of(spread_element.value) {
                        bind(lhs, nested, prefix, next_index, true, scope, ctx);
                        continue;
                    }
                    let spread_type = resolve_rhs_with_scope(spread_element.value, scope, ctx);
                    let count = (!spread_type.is_empty())
                        .then(|| spread_int_key_count(&ResolvedType::types_joined(&spread_type)))
                        .flatten();
                    *next_index = next_index
                        .zip(count)
                        .and_then(|(next, count)| next.checked_add(count));
                    continue;
                }
                ArrayElement::Missing(_) => continue,
            };
            let mut keys = prefix.to_vec();
            keys.push(key);
            if let Some(nested) = elements_of(value) {
                bind(lhs, nested, &keys, &mut Some(0), false, scope, ctx);
                continue;
            }
            let Expression::UnaryPrefix(prefix_op) = value else {
                continue;
            };
            if !matches!(prefix_op.operator, UnaryPrefixOperator::Reference(_)) {
                continue;
            }
            let Expression::Variable(Variable::Direct(dv)) =
                crate::parser::unwrap_parens(prefix_op.operand)
            else {
                continue;
            };
            let name = bytes_to_str(dv.name);
            if name == lhs || name == "$this" {
                continue;
            }
            scope.add_reference(
                name,
                RefTarget::Element {
                    base: atom(lhs),
                    keys,
                    subject: None,
                },
            );
        }
    }

    let Some(elements) = elements_of(rhs) else {
        return;
    };
    if takes_reference(elements) {
        bind(lhs, elements, &[], &mut Some(0), false, scope, ctx);
    }
}

/// How many integer keys spreading a value of type `ty` into an array
/// literal takes up, when every value it may be agrees: a spread renumbers
/// integer keys from the next free one and keeps string keys.  `None` for
/// a size that is not known, or not the same for every alternative.
fn spread_int_key_count(ty: &PhpType) -> Option<i64> {
    let mut count = None;
    for member in ty.union_members() {
        let member_count = match member.shape_entries() {
            Some(entries) if member.is_array_like() => {
                let mut ints = 0i64;
                for entry in entries {
                    let int_key = entry
                        .key
                        .as_deref()
                        .is_none_or(|key| crate::php_type::canonical_int_key(key).is_some());
                    if int_key {
                        if entry.optional {
                            return None;
                        }
                        ints += 1;
                    }
                }
                ints
            }
            _ if member.is_array_like()
                && member
                    .iterable_key_type()
                    .is_some_and(|key| key.is_string_subtype()) =>
            {
                0
            }
            _ => return None,
        };
        match count {
            None => count = Some(member_count),
            Some(seen) if seen != member_count => return None,
            Some(_) => {}
        }
    }
    count
}

/// Whether the array variable holding `array` (with `declared` saying
/// whether the variable exists at all) can be missing the entry the
/// literal `keys` lead to: some alternative of it is a sealed shape that
/// lists no such key.
///
/// An optional entry (`key?: T`) is not counted as missing, matching how
/// a read of one is typed.
fn element_missing(array: &[ResolvedType], declared: bool, keys: &[ArrayWriteKey]) -> bool {
    fn missing(ty: &PhpType, keys: &[ArrayWriteKey]) -> bool {
        let Some((key, rest)) = keys.split_first() else {
            return false;
        };
        let Some(key) = key.literal() else {
            return false;
        };
        ty.union_members().iter().any(|member| {
            member.shape_entries().is_some()
                && member.as_unsealed_shape().is_none()
                && member
                    .shape_entry(&key)
                    .is_none_or(|entry| missing(&entry.value_type, rest))
        })
    }
    if array.is_empty() {
        return !declared;
    }
    missing(&ResolvedType::types_joined(array), keys)
}

/// Give a `new X()` stored in a property the template arguments the
/// property declares, when the call itself bound none of them.
///
/// Nothing in `new \SplObjectStorage()` says what the storage will hold, so
/// its templates fall back to their bounds (`SplObjectStorage<object,
/// mixed>`); stored in a property declared `SplObjectStorage<DateTime,
/// null>` it is the object that declaration describes (PHPStan infers the
/// same).  A call that did bind a template keeps what it bound, and so does
/// an object of a class other than the declared one.
fn adopt_declared_type_args(
    lhs: &Expression<'_>,
    rhs: &Expression<'_>,
    rhs_types: &mut [ResolvedType],
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if !matches!(
        crate::parser::unwrap_parens(rhs),
        Expression::Instantiation(_)
    ) {
        return;
    }
    let [rt] = rhs_types else {
        return;
    };
    let Some(cls) = rt.class_info.as_ref() else {
        return;
    };
    let TypeKind::Generic(created) = rt.type_string.kind() else {
        return;
    };
    let unbound = cls.template_params.len() == created.args.len()
        && cls
            .template_params
            .iter()
            .zip(created.args.iter())
            .all(|(name, arg)| {
                let fallback = cls
                    .template_param_defaults
                    .get(name)
                    .or_else(|| cls.template_param_bounds.get(name))
                    .cloned()
                    .unwrap_or_else(PhpType::mixed);
                *arg == fallback
            });
    if !unbound {
        return;
    }
    let (object, prop_name) = match lhs {
        Expression::Access(Access::Property(pa)) => (pa.object, &pa.property),
        Expression::Access(Access::NullSafeProperty(pa)) => (pa.object, &pa.property),
        _ => return,
    };
    let ClassLikeMemberSelector::Identifier(ident) = prop_name else {
        return;
    };
    let prop_name = bytes_to_str(ident.value);
    let declared = match object {
        Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this" => {
            crate::inheritance::resolve_property_type_hint(
                ctx.current_class,
                prop_name,
                ctx.file.class_loader,
            )
        }
        _ => ResolvedType::into_arced_classes(resolve_rhs_with_scope(object, scope, ctx))
            .iter()
            .find_map(|owner| {
                crate::inheritance::resolve_property_type_hint(
                    owner,
                    prop_name,
                    ctx.file.class_loader,
                )
            }),
    };
    let Some(declared) = declared else {
        return;
    };
    let declared = declared.non_null_type().unwrap_or(declared);
    if let TypeKind::Generic(g) = declared.kind()
        && g.args.len() == created.args.len()
        && crate::util::short_name(&g.name).eq_ignore_ascii_case(&cls.name)
        && (ctx.file.class_loader)(Fqn::new(&g.name)).is_some_and(|c| c.fqn() == cls.fqn())
    {
        rt.type_string = declared;
    }
}

/// Record what a plain `$name = rhs` assignment leaves in `name`, given
/// the types `rhs` resolved to (possibly none).
pub(crate) fn record_assigned_value(
    lhs_name: &str,
    rhs: &Expression<'_>,
    rhs_types: Vec<ResolvedType>,
    scope: &mut ScopeState,
) {
    if !rhs_types.is_empty() {
        scope.set(lhs_name, rhs_types);
    } else if !scope.get(lhs_name).is_empty() && rhs_fails_on_resolved_receiver(rhs, scope) {
        // The right-hand side did not resolve, so nothing is known
        // about what the variable now holds — but the value it held
        // before the assignment is gone either way. Keeping the old
        // type is what made `$acc = $acc->merge($x)` (with `$x`
        // unresolved) report a member access on the `null` that
        // `$acc` was initialised with.
        //
        // Flagging it as unresolved is what keeps the loss local: a
        // join with a path that still knows the type takes that
        // path's answer, so `$acc = $acc->missing()` inside a loop
        // reports the missing member rather than turning `$acc`
        // unknown for the rest of the body.
        scope.set_unknown(lhs_name);
    } else {
        // Nothing was known about the variable beforehand, or the
        // failure came from somewhere the answer was already "could
        // be anything". Neither is a type this walk lost, so the
        // entry is the plain unknown a join treats as top.
        scope.set_untyped(lhs_name);
    }
}

/// Whether a right-hand side that resolved to nothing failed on a member
/// of a class the walker did resolve.
///
/// This is the one shape where the failure is the walker's own and it
/// says so out loud: the receiver is a known class, the member is not on
/// it, and `unknown_member` is reported on this very line. Anything else
/// — a value that had no type to start with, a chain that already lost
/// the thread further up — is a failure inherited from somewhere the
/// answer was already "could be anything", and passing it on is all the
/// assignment does.
///
/// The receiver is read straight out of the scope rather than resolved,
/// so this costs nothing on a path that is already a dead end. It also
/// keeps the answer to the accumulator idiom the flag exists for —
/// `$acc = $acc->…`, whose receiver is the variable being written — and
/// leaves a longer chain alone, which is the right way round: the deeper
/// the chain, the likelier it is that what failed was some link of it
/// rather than the member on the end.
fn rhs_fails_on_resolved_receiver(rhs: &Expression<'_>, scope: &ScopeState) -> bool {
    let receiver = match rhs {
        Expression::Call(Call::Method(call)) => call.object,
        Expression::Call(Call::NullSafeMethod(call)) => call.object,
        Expression::Access(Access::Property(access)) => access.object,
        Expression::Access(Access::NullSafeProperty(access)) => access.object,
        _ => return false,
    };
    let Expression::Variable(Variable::Direct(var)) = receiver else {
        return false;
    };
    scope
        .get(bytes_to_str(var.name))
        .iter()
        .any(|rt| rt.class_info.is_some())
}

/// Whether writing `prop_name` on a `cls` from where the walk is reaches
/// `__set` because the property is not visible there: a private property
/// written from outside its class, or a protected one from outside its
/// hierarchy.
fn writes_hidden_property_through_set(
    cls: &ClassInfo,
    prop_name: &str,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
        cls,
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    );
    let Some(property) = merged
        .properties
        .iter()
        .find(|p| p.name == prop_name && !p.is_virtual)
    else {
        return false;
    };
    let here = ctx.current_class.fqn();
    let owner = cls.fqn();
    let visible = match property.visibility {
        crate::types::Visibility::Public => true,
        crate::types::Visibility::Private => here.eq_ignore_ascii_case(&owner),
        crate::types::Visibility::Protected => {
            here.eq_ignore_ascii_case(&owner)
                || crate::class_lookup::is_subclass_of(&here, &owner, ctx.file.class_loader)
                || crate::class_lookup::is_subclass_of(&owner, &here, ctx.file.class_loader)
        }
    };
    !visible && merged.has_method("__set")
}

/// Whether `$obj->prop = …` writes through the subject class's `__set`
/// magic method instead of storing the value in a real property.
///
/// Returns `false` whenever no subject class resolves: without a class
/// there is no evidence of a magic setter, and the write is recorded as
/// before.
fn property_write_dispatches_to_magic_set(
    lhs: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let (object, selector) = match lhs {
        Expression::Access(Access::Property(pa)) => (pa.object, &pa.property),
        Expression::Access(Access::NullSafeProperty(pa)) => (pa.object, &pa.property),
        _ => return false,
    };
    let ClassLikeMemberSelector::Identifier(ident) = selector else {
        return false;
    };
    let prop_name = bytes_to_str(ident.value);
    let is_magic = |cls: &ClassInfo| {
        crate::virtual_members::property_write_is_magic(
            cls,
            prop_name,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        ) || writes_hidden_property_through_set(cls, prop_name, ctx)
    };

    // `$this` and plain variables are answered from the walker's own
    // state, so the common write shapes cost no resolution: `$this` is
    // the class the walk is inside unless a callee bound the closure
    // being walked to another object.  A union subject is magic as soon
    // as one member routes the write through `__set`: the recorded type
    // would have no authority over what that member's `__get` returns.
    let object = crate::parser::unwrap_parens(object);
    if let Expression::Variable(Variable::Direct(dv)) = object {
        let var_name = bytes_to_str(dv.name);
        if var_name == "$this" && !scope.rebound_this {
            return is_magic(ctx.current_class);
        }
        return scope
            .get(var_name)
            .iter()
            .filter_map(|rt| rt.class_info.as_deref())
            .any(is_magic);
    }
    resolve_rhs_with_scope(object, scope, ctx)
        .iter()
        .filter_map(|rt| rt.class_info.as_deref())
        .any(is_magic)
}

/// Process compound assignment operators (`+=`, `-=`, `/=`, `*=`, etc.).
///
/// The result type depends on the operator kind:
/// - `.=` → string
/// - `%=` → int
/// - `<<=`, `>>=`, `&=`, `|=`, `^=` → int
/// - `+=`, `-=`, `*=`, `/=`, `**=` → int|float
/// - `??=` → union of LHS non-null type and RHS type
pub(crate) fn process_compound_assignment<'b>(
    assignment: &'b Assignment<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    use mago_syntax::cst::assignment::AssignmentOperator;

    let var_name = match assignment.lhs {
        Expression::Variable(Variable::Direct(dv)) => bytes_to_str(dv.name).to_string(),
        // `$totals[(string) $item] ??= 0;` stores the element's non-null
        // half or the fallback into the array, whatever the key is spelled
        // as: it is the same write `=` makes with that value.
        Expression::ArrayAccess(array_access)
            if matches!(assignment.operator, AssignmentOperator::Coalesce(_)) =>
        {
            let combined = coalesce_assign_value(
                resolve_rhs_with_scope(assignment.lhs, scope, ctx),
                resolve_rhs_with_scope(assignment.rhs, scope, ctx),
            );
            super::array_assignment::process_array_key_write(array_access, combined, scope, ctx);
            return;
        }
        // `$this->regexp ??= $this->generate();` leaves the property
        // non-null just as surely as the same operator leaves a local
        // non-null, and the scope names a member path the same way it
        // names a local.  Only `??=` is routed this way: the arithmetic
        // operators below read the target's current type, which a member
        // path the scope has never seen does not have.
        _ if matches!(assignment.operator, AssignmentOperator::Coalesce(_)) => {
            match crate::type_engine::type_ops::condition_facts::expr_to_subject_key(assignment.lhs)
            {
                Some(key) => key,
                None => return,
            }
        }
        // `$totals[$key]['count'] += $n;` and `$this->total += $n;` write
        // the operator's result back into the element or property, the
        // same as spelling it out with `=` would.
        Expression::ArrayAccess(_)
        | Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_),
        ) => {
            if let Some(result_type) = compound_assignment_result(
                &assignment.operator,
                || resolve_rhs_with_scope(assignment.lhs, scope, ctx),
                || resolve_rhs_with_scope(assignment.rhs, scope, ctx),
            ) {
                write_back_element_or_member(assignment.lhs, result_type, scope, ctx);
            }
            return;
        }
        _ => return,
    };
    if matches!(assignment.operator, AssignmentOperator::Coalesce(_)) {
        // A member path the scope has not narrowed yet still has a
        // declared type, and `??=` only keeps that type's non-null half —
        // reading nothing there would drop every alternative the
        // declaration allows besides the fallback's.
        let lhs_types = match scope.get(&var_name) {
            [] => resolve_rhs_with_scope(assignment.lhs, scope, ctx),
            existing => existing.to_vec(),
        };
        let rhs_types = resolve_rhs_with_scope(assignment.rhs, scope, ctx);
        // `$x ??= throw …` on a value that is always `null` always throws,
        // so nothing runs past it.
        let always_null =
            !lhs_types.is_empty() && lhs_types.iter().all(|rt| rt.type_string.is_null());
        let never_returns = matches!(
            crate::parser::unwrap_parens(assignment.rhs),
            Expression::Throw(_)
        ) || (!rhs_types.is_empty()
            && rhs_types.iter().all(|rt| rt.type_string.is_never()));
        if always_null && never_returns {
            mark_exhausted(&var_name, scope);
            return;
        }
        let combined = coalesce_assign_value(lhs_types, rhs_types);
        if !combined.is_empty() {
            scope.set(&var_name, combined);
        } else if !scope.contains(&var_name) {
            scope.set_empty(&var_name);
        }
        return;
    }

    // `??=` was handled above and plain `=` never reaches here.
    let Some(result_type) = compound_assignment_result(
        &assignment.operator,
        || scope.get(&var_name).to_vec(),
        || resolve_rhs_with_scope(assignment.rhs, scope, ctx),
    ) else {
        return;
    };

    // The variable holds a new value, so what was recorded against reads
    // that use it (`$tokens[$i]`) describes the old one.
    scope.invalidate_dependent_keys(&var_name);
    scope.invalidate_proofs(&var_name);
    scope.set(&var_name, vec![ResolvedType::from_type_string(result_type)]);
}

/// The value an assignment `expr` yields, read once the walker has already
/// made its write to `scope`.
///
/// An arithmetic or `.=` assignment yields what it left in its target, and
/// [`process_compound_assignment`] has already put it there: combining the
/// operands again would apply the operator a second time (`$k = ($j += 1)`
/// reading `$j` as already incremented).  Plain `=` yields its right-hand
/// side, followed through a chain so the innermost assignment is read the
/// same way.  `??=` gives the same answer before and after its write, as
/// does a target the compound handler leaves alone.
pub(crate) fn assignment_value_after_write<'b>(
    expr: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    let Expression::Assignment(assignment) = crate::parser::unwrap_parens(expr) else {
        return resolve_rhs_with_scope(expr, scope, ctx);
    };
    if assignment.operator.is_assign() {
        if matches!(
            crate::parser::unwrap_parens(assignment.rhs),
            Expression::Assignment(_)
        ) {
            return assignment_value_after_write(assignment.rhs, scope, ctx);
        }
        return resolve_rhs_with_scope(assignment.rhs, scope, ctx);
    }
    compound_target_after_write(assignment, scope, ctx)
        .unwrap_or_else(|| resolve_rhs_with_scope(expr, scope, ctx))
}

/// What the target of an arithmetic or `.=` assignment holds once
/// [`process_compound_assignment`] has written it, or `None` for `??=` and
/// plain `=`, and for a target that handler does not write.
pub(crate) fn compound_target_after_write<'b>(
    assignment: &'b Assignment<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    use mago_syntax::cst::assignment::AssignmentOperator;

    if matches!(
        assignment.operator,
        AssignmentOperator::Assign(_) | AssignmentOperator::Coalesce(_)
    ) {
        return None;
    }
    match assignment.lhs {
        Expression::Variable(Variable::Direct(dv)) => {
            Some(scope.get(bytes_to_str(dv.name)).to_vec())
        }
        Expression::ArrayAccess(_)
        | Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_),
        ) => Some(resolve_rhs_with_scope(assignment.lhs, scope, ctx)),
        _ => None,
    }
}

/// Store `value` in the array element (`$a['k']`) or property
/// (`$this->p`, `self::$p`) that `lhs` names, the write-back an increment
/// or an arithmetic compound assignment performs on it.
///
/// Returns `false` when `lhs` is neither, leaving it to the caller.
pub(crate) fn write_back_element_or_member<'b>(
    lhs: &'b Expression<'b>,
    value: PhpType,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    match lhs {
        Expression::ArrayAccess(array_access) => {
            super::array_assignment::process_array_key_write(
                array_access,
                vec![ResolvedType::from_type_string(value)],
                scope,
                ctx,
            );
            true
        }
        Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_),
        ) => {
            let Some(key) = condition_facts::expr_to_subject_key(lhs) else {
                return true;
            };
            if property_write_dispatches_to_magic_set(lhs, scope, ctx) {
                scope.remove(&key);
                scope.invalidate_dependent_keys(&key);
                return true;
            }
            scope.invalidate_dependent_keys(&key);
            scope.invalidate_proofs(&key);
            scope.set(&key, vec![ResolvedType::from_type_string(value)]);
            true
        }
        _ => false,
    }
}

/// Rewrite a `void` call result to `null` before it is stored as a
/// variable's type.
///
/// PHP has no `void` value: a `void`-declared function implicitly returns
/// `null`, so a variable assigned from such a call holds `null`, not
/// `void`. This is scoped to the assignment funnel rather than the RHS
/// pipeline itself, so a call's resolved type still reads as `void`
/// wherever that distinction matters outside of a variable holding it
/// (e.g. the argument-type-mismatch diagnostic reports a `void` argument
/// as always wrong, even against a nullable parameter).
fn normalize_void_assignment(mut resolved: Vec<ResolvedType>) -> Vec<ResolvedType> {
    for rt in &mut resolved {
        if rt.type_string.is_void() {
            rt.type_string = PhpType::null();
            rt.class_info = None;
        } else if let TypeKind::Union(members) = rt.type_string.kind()
            && members.iter().any(PhpType::is_void)
        {
            let members = members
                .iter()
                .map(|m| {
                    if m.is_void() {
                        PhpType::null()
                    } else {
                        m.clone()
                    }
                })
                .collect();
            rt.type_string = PhpType::union(members).simplified();
        }
    }
    resolved
}

/// Resolve the type of an RHS expression using the current scope.
///
/// This is the key integration point: instead of calling
/// `resolve_variable_types` (which would recurse), we build a
/// `VarResolutionCtx` that already has the answer for any variable
/// references in the RHS — the forward walker has already resolved
/// them.
///
/// We delegate to `resolve_rhs_expression` with a `VarResolutionCtx`
/// whose `scope_var_resolver` reads directly from the forward walker's
/// in-progress `ScopeState`.  For bare variable references in the RHS,
/// we intercept them and return the scope-based result directly.
pub(crate) fn resolve_rhs_with_scope<'b>(
    rhs: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    resolve_rhs_with_types(rhs, scope, ctx, None)
}

/// [`resolve_rhs_with_scope`], reading the sub-expression types
/// [`process_expr`] recorded where they ran instead of re-deriving them
/// from `scope`, which holds what the expression's writes left behind.
pub(crate) fn resolve_rhs_with_types<'b>(
    rhs: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    expr_types: Option<&ExprTypes>,
) -> Vec<ResolvedType> {
    resolve_rhs_in_scope(rhs, scope, ctx, expr_types, false)
}

/// [`resolve_rhs_with_scope`] for the value `rhs` has once every `?->`
/// receiver in it is set: what the same expression spelled with `->`
/// returns.  See [`VarResolutionCtx::nullsafe_receivers_set`].
///
/// [`VarResolutionCtx::nullsafe_receivers_set`]: crate::type_engine::resolver::VarResolutionCtx::nullsafe_receivers_set
pub(crate) fn resolve_rhs_with_receivers_set<'b>(
    rhs: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Vec<ResolvedType> {
    resolve_rhs_in_scope(rhs, scope, ctx, None, true)
}

fn resolve_rhs_in_scope<'b>(
    rhs: &'b Expression<'b>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    expr_types: Option<&ExprTypes>,
    nullsafe_receivers_set: bool,
) -> Vec<ResolvedType> {
    // `(expr)` has the type of `expr`.  Unwrap first so the shapes matched
    // below, and the types `process_expr` recorded for the inner node (a
    // by-reference call's result, read from before its write), apply to a
    // parenthesized value too.
    let rhs = crate::parser::unwrap_parens(rhs);
    if let Some(recorded) = expr_types.and_then(|types| types.get(rhs)) {
        return recorded.to_vec();
    }

    // An assignment used as a value (`$a = $b = expr`, `$a = ($x /= 2)`,
    // `$x = $cache[$k] ??= expensive()`) evaluates to what it leaves in
    // its target.  Its operands are resolved through here rather than the
    // RHS pipeline, so `$a = $b = Foo::class` keeps the class-string this
    // function gives `Foo::class`.
    if let Expression::Assignment(assignment) = rhs {
        return assignment_value(
            &assignment.operator,
            || {
                resolve_rhs_in_scope(
                    assignment.lhs,
                    scope,
                    ctx,
                    expr_types,
                    nullsafe_receivers_set,
                )
            },
            || {
                resolve_rhs_in_scope(
                    assignment.rhs,
                    scope,
                    ctx,
                    expr_types,
                    nullsafe_receivers_set,
                )
            },
        );
    }

    // For bare variable references, read directly from scope.
    // This is the O(1) path that replaces the recursive backward scan.
    if let Expression::Variable(Variable::Direct(dv)) = rhs {
        let var_name = bytes_to_str(dv.name).to_string();
        let from_scope = scope.get(&var_name);
        if !from_scope.is_empty() {
            return from_scope.to_vec();
        }
        // Variable not in scope — fall through to rhs_resolution which
        // handles some special patterns.
    }

    // ── Fast paths for expressions whose type is known structurally ──
    // These avoid the full resolve_rhs_expression round-trip for
    // common patterns where the result type depends only on the
    // expression kind, not on the operand types.

    // Type casts (`(int) $x`), `!`, `~`, and the signs `-`/`+`.  A cast a
    // check narrowed earlier (`(int) $x` after `ctype_digit($x)`) reads
    // the entry the check left under the cast's key instead.
    if let Expression::UnaryPrefix(prefix) = rhs
        && prefix.operator.is_cast()
        && let Some(key) = crate::type_engine::type_ops::condition_facts::expr_to_subject_key(rhs)
        && let narrowed = scope.get(&key)
        && !narrowed.is_empty()
    {
        return narrowed.to_vec();
    }
    if let Expression::UnaryPrefix(prefix) = rhs
        && let Some(ty) = super::super::rhs_resolution::unary_prefix_result_type(
            &prefix.operator,
            prefix.operand,
            || {
                resolve_rhs_in_scope(
                    prefix.operand,
                    scope,
                    ctx,
                    expr_types,
                    nullsafe_receivers_set,
                )
            },
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        )
    {
        return vec![ResolvedType::from_type_string(ty)];
    }

    // For all other expressions, delegate to the existing RHS resolver
    // with a scope-based variable resolver injected.  When
    // `resolve_rhs_expression` (or its sub-functions like
    // `resolve_rhs_method_call_inner`, `resolve_rhs_property_access`)
    // need to resolve a variable's type, they call `resolve_var_types`
    // which checks `scope_var_resolver` first.  This reads directly
    // from the forward walker's in-progress `ScopeState`, bypassing
    // `resolve_variable_types` entirely.
    let rhs_offset = rhs.span().start.offset;
    let dummy_var = "$__rhs";
    let scope_locals = &scope.locals;
    let scope_resolver = |var_name: &str| -> Vec<ResolvedType> {
        scope_locals
            .get_named(var_name)
            .cloned()
            .unwrap_or_default()
    };
    let scope_contains = |var_name: &str| -> bool { scope_locals.contains_named(var_name) };
    let var_ctx = crate::type_engine::resolver::VarResolutionCtx {
        scope_contains_resolver: Some(&scope_contains),
        expr_types,
        nullsafe_receivers_set,
        ..ctx.var_ctx_for_with_scope(dummy_var, rhs_offset, &scope_resolver, Some(scope.proofs()))
    };

    let result = super::super::rhs_resolution::resolve_rhs_expression(rhs, &var_ctx);
    if !result.is_empty() {
        return normalize_void_assignment(result);
    }

    // ── Structural fallbacks ────────────────────────────────────
    // When resolve_rhs_expression returns empty, infer the type
    // purely from the expression structure.  These only fire as a
    // last resort so they never override a more precise result.

    // Composite strings are not scalar literals and may not be handled by the
    // canonical literal resolver. Exact scalar literals have no fallback here:
    // reintroducing broad int/string/float types would silently undo its
    // precision whenever resolution regressed or hit a recursion guard.
    if matches!(rhs, Expression::CompositeString(_)) {
        return vec![ResolvedType::from_type_string(PhpType::string())];
    }

    result
}

/// Seed PHP superglobals (`$_SERVER`, `$_GET`, `$_POST`, etc.) into the
/// scope as `array` so that accesses on them resolve correctly.
/// PHP makes these available in every scope without
/// an explicit `global` declaration.
pub(crate) fn seed_superglobals(scope: &mut ScopeState) {
    let array_type = vec![ResolvedType::from_type_string(PhpType::named(atom(
        "array",
    )))];
    for name in crate::scope_collector::AUTO_GLOBALS {
        scope.set(name, array_type.clone());
    }
}

/// Seed what a file's top level starts with: the globals the project's
/// `@global` tags document, the superglobals, and the variables whatever
/// runs the file hands it (see [`handed_variable_type`]).
///
/// A file's top level is global scope, so a global it reads before
/// assigning holds what the bootstrap it included left there.  A file
/// included from inside a function shares that function's scope instead,
/// which makes the tag's type a best guess for it rather than a fact.
///
/// `statements` are the file's top-level statements, whose code is where
/// the globals are looked for.
pub(crate) fn seed_top_level(
    scope: &mut ScopeState,
    statements: &[&Statement<'_>],
    ctx: &ForwardWalkCtx<'_>,
) {
    if let Some(backend) = ctx.file.backend {
        for (name, php_type) in backend.top_level_global_types(statements, ctx.file.content) {
            scope.set(&name, ctx.resolved_types_for(php_type));
        }
    }
    seed_superglobals(scope);
    if let Some(ty) = handed_variable_type(YII_PARAMS, ctx) {
        scope.set(YII_PARAMS, vec![ResolvedType::from_type_string(ty)]);
    }
    if let Some(variables) = ctx
        .file
        .backend
        .zip(ctx.file.uri)
        .and_then(|(backend, uri)| backend.magento_template_variables(uri))
    {
        for (name, ty) in variables {
            scope.set(name, ctx.resolved_types_for(ty));
        }
        // The template runs inside the engine's `render()`, so `$this` is
        // the engine rather than the class the walk is inside, of which a
        // template has none.
        scope.rebound_this = true;
    }
}

/// The variable `yiisoft/config` hands a Yii configuration file the merged
/// params in.
const YII_PARAMS: &str = "$params";

/// The type of the variable `name` that whatever runs the file being walked
/// hands its top level, when that is known: the `$params` `yiisoft/config`
/// hands a Yii configuration file, and the variables Magento's template
/// engine hands a template.
pub(crate) fn handed_variable_type(name: &str, ctx: &ForwardWalkCtx<'_>) -> Option<PhpType> {
    if name == YII_PARAMS {
        memchr::memmem::find(ctx.file.content.as_bytes(), b"$params")?;
        let backend = ctx.file.backend?;
        return backend.yii_params_type(ctx.file.uri?);
    }
    let (backend, uri) = ctx.file.backend.zip(ctx.file.uri)?;
    backend.magento_template_variable_type(uri, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn increment_decrement_preserves_only_values_that_cannot_change() {
        let text = PhpType::literal_string_raw("'a-c'");

        assert_eq!(
            type_after_increment_decrement(&text, IncrementDecrementKind::Increment),
            PhpType::literal_string_value("a-d")
        );
        assert_eq!(
            type_after_increment_decrement(&text, IncrementDecrementKind::Decrement),
            text
        );
        assert_eq!(
            type_after_increment_decrement(
                &PhpType::named(atom("number")),
                IncrementDecrementKind::Increment
            ),
            PhpType::union(vec![PhpType::int(), PhpType::float()])
        );
        assert_eq!(
            type_after_increment_decrement(
                &PhpType::named(atom("Number")),
                IncrementDecrementKind::Increment
            ),
            PhpType::named(atom("Number"))
        );
    }

    #[test]
    fn stepping_a_number_folds_like_adding_one() {
        let step = |ty: PhpType, operation| type_after_increment_decrement(&ty, operation);
        assert_eq!(
            step(PhpType::literal_int("1"), IncrementDecrementKind::Increment),
            PhpType::literal_int("2")
        );
        assert_eq!(
            step(PhpType::literal_int("5"), IncrementDecrementKind::Decrement),
            PhpType::literal_int("4")
        );
        assert_eq!(
            step(PhpType::null(), IncrementDecrementKind::Increment),
            PhpType::literal_int("1")
        );
        assert_eq!(
            step(PhpType::int(), IncrementDecrementKind::Increment),
            PhpType::int()
        );
        assert_eq!(
            step(PhpType::float(), IncrementDecrementKind::Decrement),
            PhpType::float()
        );
    }

    #[test]
    fn incrementing_a_string_literal_folds() {
        let step = |value: &str| {
            type_after_increment_decrement(
                &PhpType::literal_string_value(value),
                IncrementDecrementKind::Increment,
            )
        };
        for (before, after) in [
            ("a", "b"),
            ("Az", "Ba"),
            ("zz", "aaa"),
            ("Zz", "AAa"),
            ("a9", "b0"),
            ("", "1"),
            ("ab c1", "ab c2"),
            ("a z", "a a"),
            ("%", "%"),
            ("Zz%", "Zz%"),
        ] {
            assert_eq!(
                step(before),
                PhpType::literal_string_value(after),
                "{before}"
            );
        }
        // A numeric string with whitespace or a decimal point is a number
        // to `++`, not text to step.
        for numeric in [" 9", "9 ", "1.5"] {
            assert_eq!(
                step(numeric),
                PhpType::union(vec![PhpType::int(), PhpType::float()]),
                "{numeric}"
            );
        }
        assert_eq!(
            type_after_increment_decrement(
                &PhpType::literal_string_value(""),
                IncrementDecrementKind::Decrement
            ),
            PhpType::literal_int("-1")
        );
    }
}
