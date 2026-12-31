//! Destructuring assignments and writes into an array variable.

use super::*;

use mago_span::HasSpan;

use crate::atom::{Atom, atom, bytes_to_str};
use crate::class_lookup::ResolvedClassLoader;
use crate::php_type::{KeyOrder, PhpType, TypeKind};
use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::type_ops::condition_facts;
use crate::types::ResolvedType;

use super::super::array_shape_writes::ArrayWriteKey;
use super::scope_state::RefTarget;

/// Process array destructuring assignments.
///
/// Resolves the RHS type once, then walks the LHS pattern to assign
/// types to each destructured variable.  Handles nested patterns like
/// `[$a, [$b, $c]] = $nested` by recursing into inner array/list
/// expressions.
pub(crate) fn process_destructuring_assignment<'b>(
    assignment: &'b Assignment<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let scope_resolver = scope.snapshot_resolver();

    // Build a temporary VarResolutionCtx just to resolve the RHS type.
    // The var_name doesn't matter here since we're resolving the RHS
    // expression, not looking up a specific variable.
    let dummy_name = String::from("$__destructuring_rhs");
    let var_ctx = ctx.var_ctx_for_with_scope(
        &dummy_name,
        assignment.span().start.offset,
        &scope_resolver,
        Some(scope.proofs()),
    );

    match destructuring_rhs_type(assignment, &var_ctx) {
        Some(ref rhs_type) => {
            let source = destructured_source(assignment.rhs, scope, ctx);
            // What an array only a docblock describes holds is no more
            // certain than the docblock.
            let documented = native_bound_of_value(assignment.rhs, &[], scope, ctx).is_some();
            bind_destructured_pattern(
                assignment.lhs,
                rhs_type,
                documented,
                source.as_ref(),
                scope,
                ctx,
            );
        }
        None => {
            // Taking an element of a variable that does not exist by
            // reference makes it an array holding that element.
            let source = destructured_source(assignment.rhs, scope, ctx);
            match source {
                Some((base, ref keys))
                    if keys.is_empty()
                        && !scope.contains(&base)
                        && pattern_takes_reference(assignment.lhs) =>
                {
                    bind_destructured_pattern(
                        assignment.lhs,
                        &PhpType::array_shape(Vec::new()),
                        false,
                        source.as_ref(),
                        scope,
                        ctx,
                    );
                }
                _ => forget_destructured_vars(assignment.lhs, scope, ctx),
            }
        }
    }
}

/// The array variable a destructuring takes apart, with the keys of the
/// element of it the right-hand side reads (`$rows['first']`): where a
/// by-reference target (`[&$x] = $rows['first']`) is bound.  `None` for a
/// value no variable holds.
fn destructured_source(
    rhs: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<(Atom, Vec<ArrayWriteKey>)> {
    match crate::parser::unwrap_parens(rhs) {
        Expression::Variable(Variable::Direct(dv)) => {
            let name = bytes_to_str(dv.name);
            (name != "$this").then(|| (atom(name), Vec::new()))
        }
        Expression::ArrayAccess(access) => {
            let (base, chain) =
                super::super::array_shape_writes::extract_nested_array_access_chain(access)?;
            if condition_facts::is_member_path_key(&base) {
                return None;
            }
            let keys = array_write_keys(&chain, &[], scope, ctx, None);
            Some((atom(&base), keys))
        }
        _ => None,
    }
}

/// Drop what a variable a destructuring writes stood for: the keys read
/// through it (`$tokens[$i]`) and the proofs it held (`$count` standing
/// for `count($list)`) describe the value the write replaced, as they do
/// for a plain assignment.
fn forget_what_variable_stood_for(name: &str, scope: &mut ScopeState) {
    scope.invalidate_dependent_keys(name);
    scope.invalidate_proofs(name);
}

/// The type a destructuring assignment takes apart: what an inline `@var`
/// docblock above it says about the value when it says anything, otherwise
/// its right-hand side, with type aliases expanded so shapes and generics
/// can be read off it.
pub(crate) fn destructuring_rhs_type(
    assignment: &Assignment<'_>,
    var_ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let stmt_offset = assignment.span().start.offset as usize;
    let rhs_var = match assignment.rhs {
        Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name)),
        _ => None,
    };
    let raw_type = preceding_var_type_of_value(var_ctx.file.content, stmt_offset, rhs_var)
        .map(|vt| var_ctx.written_names().resolve_type(&vt))
        .or_else(|| {
            super::super::iterable_elements::resolve_expression_type(assignment.rhs, var_ctx)
        })?;

    Some(
        crate::type_engine::type_ops::aliases::resolve_type_alias_typed(
            &raw_type,
            &var_ctx.current_class.fqn(),
            var_ctx.file.all_classes,
            var_ctx.file.class_loader,
        )
        .unwrap_or(raw_type),
    )
}

/// Record every target in a destructuring LHS pattern as holding an
/// unknown value.  A destructuring writes each of its targets whatever
/// the RHS turns out to be, so one whose element could not be typed loses
/// the value it held before, the way a plain assignment from an
/// unresolvable RHS does.  The entry stays in scope, which lets later
/// assert narrowing seed a type for it.
pub(crate) fn forget_destructured_vars<'b>(
    lhs: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let elements: Vec<&ArrayElement<'b>> = match lhs {
        Expression::Array(arr) => arr.elements.iter().collect(),
        Expression::List(list) => list.elements.iter().collect(),
        _ => return,
    };

    for elem in elements {
        let value_expr = match elem {
            ArrayElement::KeyValue(kv) => kv.value,
            ArrayElement::Value(val) => val.value,
            _ => continue,
        };
        match value_expr {
            Expression::Variable(Variable::Direct(dv)) => {
                let name = bytes_to_str(dv.name);
                forget_what_variable_stood_for(name, scope);
                scope.set_unknown(name);
            }
            Expression::Array(_) | Expression::List(_) => {
                forget_destructured_vars(value_expr, scope, ctx);
            }
            target if super::property_writes::is_property_target(target) => {
                if let Some(key) = condition_facts::expr_to_subject_key(target) {
                    scope.remove(&key);
                }
            }
            target => {
                let key_types = process_write_keys(target, scope, ctx);
                process_element_target_write(target, Vec::new(), scope, ctx, Some(&key_types));
            }
        }
    }
}

/// Recursively bind types from a destructuring LHS pattern against a
/// resolved RHS type.  For each variable in the pattern, extracts the
/// corresponding type from the RHS type (via shape key or positional
/// index) and sets it in scope.  For nested array/list sub-patterns,
/// recurses with the extracted element type.  `documented` says that only a
/// docblock declares that type (see [`ScopeState::native_bounds`]).
///
/// `source` is the array variable the value is read from and the keys
/// leading to it there, when a variable holds it: a target taken by
/// reference (`[&$x]`) is bound to its element, as `$x = &$list[0]` would.
pub(crate) fn bind_destructured_pattern<'b>(
    lhs: &'b Expression<'b>,
    rhs_type: &PhpType,
    documented: bool,
    source: Option<&(Atom, Vec<ArrayWriteKey>)>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let elements: Vec<&ArrayElement<'b>> = match lhs {
        Expression::Array(arr) => arr.elements.iter().collect(),
        Expression::List(list) => list.elements.iter().collect(),
        _ => return,
    };

    let mut bound: Vec<(&str, Option<String>)> = Vec::new();
    let mut positional_index: usize = 0;
    for elem in elements {
        // The keys of the element in `source`, built the way an array
        // literal taking `&$x` builds them.
        let element_keys = |key: ArrayWriteKey| {
            source.map(|(base, prefix)| {
                let mut keys = prefix.clone();
                keys.push(key);
                (*base, keys)
            })
        };
        let (value_expr, shape_key, element_source) = match elem {
            ArrayElement::KeyValue(kv) => {
                let key_types = process_expr(kv.key, scope, ctx);
                let key = condition_facts::array_index_literal_key(kv.key);
                let element_source = source.and_then(|_| {
                    array_write_keys(&[kv.key], &[], scope, ctx, Some(&key_types))
                        .pop()
                        .and_then(element_keys)
                });
                (kv.value, key, element_source)
            }
            ArrayElement::Value(val) => {
                let key = Some(positional_index.to_string());
                let element_source = element_keys(ArrayWriteKey::Keyed {
                    key_type: PhpType::literal_int(positional_index.to_string()),
                    slot: Some(positional_index),
                    existing: true,
                    built: false,
                });
                positional_index += 1;
                (val.value, key, element_source)
            }
            // A hole (`[, $second]`) names nothing but still consumes the
            // position, so every later element shifts along with it.
            ArrayElement::Missing(_) => {
                positional_index += 1;
                continue;
            }
            _ => continue,
        };

        let elem_type = destructured_value_type(rhs_type, shape_key.as_deref(), ctx);

        // `[&$x] = $list` binds `$x` to the element by reference, which
        // takes it out of whatever it shared a value with before.
        let mut by_reference = false;
        let value_expr = match value_expr {
            Expression::UnaryPrefix(prefix)
                if matches!(prefix.operator, UnaryPrefixOperator::Reference(_)) =>
            {
                if let Expression::Variable(Variable::Direct(dv)) = prefix.operand {
                    let name = bytes_to_str(dv.name);
                    scope.detach_reference_captures(name);
                    scope.unbind_reference(&atom(name));
                    by_reference = true;
                }
                prefix.operand
            }
            _ => value_expr,
        };
        // PHP takes the elements in turn, finding where each one goes
        // (`[$a[$i++], $b[$i]] = …`) once the ones before it are written.
        let target_key_types = process_write_keys(value_expr, scope, ctx);
        let bind_element = |name: &str, scope: &mut ScopeState| {
            if let Some((base, keys)) = element_source.clone()
                && by_reference
                && base.as_str() != name
            {
                scope.bind_reference(
                    name,
                    RefTarget::Element {
                        base,
                        keys,
                        subject: None,
                    },
                );
            }
        };
        // Taking a missing element by reference creates it, holding `null`,
        // as `$x = &$list[0]` does.  Only a literal key says which entry
        // that is.
        let creates_element = |scope: &ScopeState| {
            element_source.as_ref().is_some_and(|(base, keys)| {
                keys.iter().all(|key| key.literal().is_some())
                    && super::assignment::element_missing(
                        scope.get(base),
                        scope.contains(base),
                        keys,
                    )
            })
        };

        match (value_expr, elem_type) {
            (Expression::Variable(Variable::Direct(dv)), elem_type)
                if by_reference && creates_element(scope) =>
            {
                let name = bytes_to_str(dv.name);
                forget_what_variable_stood_for(name, scope);
                let mut types = elem_type.map_or_else(Vec::new, |vt| ctx.resolved_types_for(vt));
                ResolvedType::extend_unique(
                    &mut types,
                    vec![ResolvedType::from_type_string(PhpType::null())],
                );
                // Bound first, so the write carries the new entry into the
                // array.
                bind_element(name, scope);
                scope.set(name, types);
                bound.push((name, shape_key));
            }
            (Expression::Array(_) | Expression::List(_), None)
                if pattern_takes_reference(value_expr) && creates_element(scope) =>
            {
                bind_destructured_pattern(
                    value_expr,
                    &PhpType::array_shape(Vec::new()),
                    false,
                    element_source.as_ref(),
                    scope,
                    ctx,
                );
            }
            (Expression::Variable(Variable::Direct(dv)), Some(vt)) => {
                let name = bytes_to_str(dv.name);
                forget_what_variable_stood_for(name, scope);
                let types = ctx.resolved_types_for(vt);
                if documented {
                    scope.set_documented(name, types);
                } else {
                    scope.set(name, types);
                }
                bind_element(name, scope);
                bound.push((name, shape_key));
            }
            (target, elem_type) if super::property_writes::is_property_target(target) => {
                let types = elem_type.map_or_else(Vec::new, |vt| ctx.resolved_types_for(vt));
                super::property_writes::record_property_write(target, types, scope, ctx);
            }
            (Expression::Array(_) | Expression::List(_), Some(vt)) => {
                bind_destructured_pattern(
                    value_expr,
                    &vt,
                    documented,
                    element_source.as_ref(),
                    scope,
                    ctx,
                );
            }
            (Expression::Variable(Variable::Direct(dv)), None) => {
                let name = bytes_to_str(dv.name);
                forget_what_variable_stood_for(name, scope);
                scope.set_unknown(name);
                bind_element(name, scope);
            }
            (Expression::Array(_) | Expression::List(_), None) => {
                forget_destructured_vars(value_expr, scope, ctx);
            }
            (target, elem_type) => {
                let types = elem_type.map_or_else(Vec::new, |vt| ctx.resolved_types_for(vt));
                process_element_target_write(target, types, scope, ctx, Some(&target_key_types));
            }
        }
    }
    record_destructured_pairings(&bound, rhs_type, scope, ctx);
}

/// Whether the destructuring pattern `pattern` takes a variable by
/// reference (`[&$x]`, `[[&$x]]`) anywhere in it.
fn pattern_takes_reference(pattern: &Expression<'_>) -> bool {
    let elements = match pattern {
        Expression::Array(arr) => arr.elements.as_slice(),
        Expression::List(list) => list.elements.as_slice(),
        _ => return false,
    };
    elements.iter().any(|element| {
        let value = match element {
            ArrayElement::KeyValue(kv) => kv.value,
            ArrayElement::Value(v) => v.value,
            _ => return false,
        };
        matches!(value, Expression::UnaryPrefix(prefix)
            if matches!(prefix.operator, UnaryPrefixOperator::Reference(_)))
            || pattern_takes_reference(value)
    })
}

/// Tie together the variables one destructuring took out of a union of
/// arrays, so a check on one narrows the others to what the arrays that
/// check leaves possible hold.
///
/// ```php
/// /** @param array{'a', int}|array{'b', string} $pair */
/// [$tag, $value] = $pair;
/// if ($tag === 'a') { $value; } // int
/// ```
///
/// `targets` are the variables bound, each with the key it was read from.
/// Each one becomes the holder of proofs about the others: shown to be
/// within what one alternative gives it, the others hold what every
/// alternative that could give it that value holds; shown to be outside
/// it, what every alternative it does not rule out holds.  A holder every
/// alternative gives the same type tells them apart no better than the
/// union does, so it holds nothing.
///
/// Replaces the proofs each holder held: every target was just rebound.
pub(crate) fn record_destructured_pairings(
    targets: &[(&str, Option<String>)],
    rhs_type: &PhpType,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if !scope.implied_narrowings.is_empty() {
        for (holder, _) in targets {
            scope.implied_narrowings.remove(&atom(holder));
        }
    }
    if targets.len() < 2 {
        return;
    }
    let mut alternatives: Vec<PhpType> = Vec::new();
    push_alternatives(rhs_type, &mut alternatives);
    if alternatives.len() < 2 {
        return;
    }
    // `table[i][k]`: what alternative `k` gives target `i`.
    let mut table: Vec<Vec<PhpType>> = Vec::with_capacity(targets.len());
    for (_, key) in targets {
        let mut column = Vec::with_capacity(alternatives.len());
        for alternative in &alternatives {
            let Some(element) = destructured_element_type(alternative, key.as_deref()) else {
                return;
            };
            column.push(element);
        }
        table.push(column);
    }

    let loader = ctx.file.class_loader;
    let overlap = |a: &PhpType, b: &PhpType| {
        !crate::php_type::values_disjoint(a, b) && !classes_apart(a, b, loader)
    };
    let union_of = |column: &[PhpType], possible: &[usize]| {
        let mut flat: Vec<PhpType> = Vec::new();
        for &m in possible {
            for member in column[m].union_members() {
                if !flat.iter().any(|seen| seen.equivalent(member)) {
                    flat.push(member.clone());
                }
            }
        }
        PhpType::union(flat)
    };

    let all = alternatives.len();
    for (i, (holder, _)) in targets.iter().enumerate() {
        let column = &table[i];
        let mut proofs: Vec<ImpliedNarrowing> = Vec::new();
        if !column.iter().all(|ty| ty.equivalent(&column[0])) {
            for k in 0..all {
                if column[..k].iter().any(|seen| seen.equivalent(&column[k])) {
                    continue;
                }
                let within: Vec<usize> = (0..all)
                    .filter(|&m| m == k || overlap(&column[k], &column[m]))
                    .collect();
                let outside: Vec<usize> = (0..all)
                    .filter(|&m| !column[m].is_subtype_of(&column[k]))
                    .collect();
                let trigger: ProofTypes =
                    std::sync::Arc::from([ResolvedType::from_type_string(column[k].clone())]);
                for (possible, trigger) in [
                    (within, ProofTrigger::Within(trigger.clone())),
                    (outside, ProofTrigger::Outside(trigger)),
                ] {
                    if possible.is_empty() || possible.len() == all {
                        continue;
                    }
                    for (j, (key, _)) in targets.iter().enumerate() {
                        if j != i {
                            proofs.push(ImpliedNarrowing {
                                trigger: trigger.clone(),
                                key: atom(key),
                                types: ctx
                                    .resolved_types_for(union_of(&table[j], &possible))
                                    .into(),
                            });
                        }
                    }
                }
            }
        }
        if !proofs.is_empty() {
            scope.implied_narrowings.insert(atom(holder), proofs);
        }
    }
}

/// The alternatives a destructured value may be, a nullable one's `null`
/// among them.
fn push_alternatives(ty: &PhpType, out: &mut Vec<PhpType>) {
    match ty.kind() {
        TypeKind::Union(members) => {
            for member in members.iter() {
                push_alternatives(member, out);
            }
        }
        TypeKind::Nullable(inner) => {
            push_alternatives(inner, out);
            out.push(PhpType::null());
        }
        _ => out.push(ty.clone()),
    }
}

/// Whether `a` and `b` name two classes neither of which extends the
/// other, which no object is an instance of both of.  Interfaces, traits
/// and classes the loader cannot find are left overlapping.
fn classes_apart(a: &PhpType, b: &PhpType, loader: &ResolvedClassLoader<'_>) -> bool {
    use crate::class_lookup::{Fqn, is_subclass_of};
    use crate::types::ClassLikeKind;
    let (Some(a), Some(b)) = (a.class_name(), b.class_name()) else {
        return false;
    };
    let is_class =
        |name: &str| loader(Fqn::new(name)).is_some_and(|class| class.kind == ClassLikeKind::Class);
    is_class(a)
        && is_class(b)
        && !a
            .trim_start_matches('\\')
            .eq_ignore_ascii_case(b.trim_start_matches('\\'))
        && !is_subclass_of(a, b, loader)
        && !is_subclass_of(b, a, loader)
}

/// [`destructured_element_type`], reading an object the way `$obj[$key]`
/// does: destructuring an `ArrayAccess` object calls its `offsetGet()`.
fn destructured_value_type(
    rhs_type: &PhpType,
    key: Option<&str>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    match rhs_type.kind() {
        TypeKind::Nullable(inner) => destructured_value_type(inner, key, ctx).map(PhpType::or_null),
        TypeKind::Union(members) if members.iter().any(PhpType::is_object_like) => {
            let mut flat: Vec<PhpType> = Vec::new();
            for member in members.iter() {
                let element = destructured_value_type(member, key, ctx)?;
                flat.extend(element.union_members().into_iter().cloned());
            }
            Some(PhpType::union(flat))
        }
        _ if rhs_type.is_object_like() => {
            crate::type_engine::variable::rhs_resolution::offset_read_type(
                rhs_type,
                key,
                &ctx.as_resolution_ctx(),
            )
            .or_else(|| destructured_element_type(rhs_type, key))
        }
        _ => destructured_element_type(rhs_type, key),
    }
}

/// The type the element under `key` of a destructured `rhs_type` holds.
///
/// A union is one of its members at runtime, so each target holds what it
/// would have read off any of them. Destructuring `null` or another scalar
/// assigns `null` to every target, so a nullable RHS hands each target its
/// element type or `null`.
pub(crate) fn destructured_element_type(rhs_type: &PhpType, key: Option<&str>) -> Option<PhpType> {
    match rhs_type.kind() {
        TypeKind::Nullable(inner) => destructured_element_type(inner, key).map(PhpType::or_null),
        TypeKind::Union(members) => {
            let mut flat: Vec<PhpType> = Vec::new();
            for member in members.iter() {
                // An element that is itself a union (`int|null`) is spread
                // out, so the `null` a nullable member adds merges with it.
                let element = destructured_element_type(member, key)?;
                flat.extend(element.union_members().into_iter().cloned());
            }
            Some(PhpType::union(flat))
        }
        _ if rhs_type.is_null()
            || rhs_type.is_bool()
            || rhs_type.is_true()
            || rhs_type.is_false()
            || rhs_type.is_int_subtype()
            || rhs_type.is_float_subtype()
            || rhs_type.is_string_subtype() =>
        {
            Some(PhpType::null())
        }
        _ => key
            .and_then(|k| rhs_type.shape_value_type(k).cloned())
            .or_else(|| rhs_type.extract_value_type(false).cloned()),
    }
}

/// Process array key assignment: `$var['key'] = expr;`
pub(crate) fn process_array_key_assignment<'b>(
    array_access: &'b ArrayAccess<'b>,
    assignment: &'b Assignment<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    expr_types: Option<&ExprTypes>,
) {
    let rhs_types = resolve_rhs_with_types(assignment.rhs, scope, ctx, expr_types);
    process_array_key_write(array_access, rhs_types, scope, ctx, expr_types);
}

/// Store `value_types` at the element `$var['key']…` names, the write both a
/// plain `=` and a compound assignment (`+=`, `.=`, …) perform.
///
/// `key_types` holds the values of keys evaluated before the write (see
/// [`process_write_keys`]), which their expressions no longer give once
/// they have run (`$a[$i++]`).
pub(crate) fn process_array_key_write<'b>(
    array_access: &'b ArrayAccess<'b>,
    value_types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    key_types: Option<&ExprTypes>,
) {
    if let Some((base_name, key_chain)) =
        super::super::array_shape_writes::extract_nested_array_access_chain(array_access)
    {
        apply_array_write(
            &base_name,
            &key_chain,
            false,
            value_types,
            scope,
            ctx,
            key_types,
        );
    }
}

/// Process array append: `$var[] = expr;` and `$var['a'][$i][] = expr;`
pub(crate) fn process_array_append<'b>(
    array_append: &'b ArrayAppend<'b>,
    assignment: &'b Assignment<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    expr_types: Option<&ExprTypes>,
) {
    let rhs_types = resolve_rhs_with_types(assignment.rhs, scope, ctx, expr_types);
    process_array_append_write(array_append, rhs_types, scope, ctx, expr_types);
}

/// Store `value_types` at the array element `target` names (`$a['k']`,
/// `$a[]`), as a destructuring or a `foreach` does with each value it hands
/// out.  Any other target is left alone.  `key_types` is as for
/// [`process_array_key_write`].
pub(crate) fn process_element_target_write<'b>(
    target: &'b Expression<'b>,
    value_types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    key_types: Option<&ExprTypes>,
) {
    match target {
        Expression::ArrayAccess(access) => {
            process_array_key_write(access, value_types, scope, ctx, key_types);
        }
        Expression::ArrayAppend(append) => {
            process_array_append_write(append, value_types, scope, ctx, key_types);
        }
        _ => {}
    }
}

/// Append `value_types` to the array `$var[]` or `$var['a'][$i][]` names.
/// `key_types` is as for [`process_array_key_write`].
fn process_array_append_write<'b>(
    array_append: &'b ArrayAppend<'b>,
    value_types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    key_types: Option<&ExprTypes>,
) {
    match array_append.array {
        Expression::Variable(Variable::Direct(dv)) => {
            let base_name = bytes_to_str(dv.name);
            apply_array_write(base_name, &[], true, value_types, scope, ctx, None);
        }
        target @ Expression::Access(Access::Property(_) | Access::StaticProperty(_)) => {
            if let Some(base_name) = condition_facts::expr_to_subject_key(target) {
                apply_array_write(&base_name, &[], true, value_types, scope, ctx, None);
            }
        }
        // `$var['a'][$i][] = …` — the append lands on the innermost level
        // of an array-access chain rather than on the variable itself.
        Expression::ArrayAccess(inner) => {
            if let Some((base_name, key_chain)) =
                super::super::array_shape_writes::extract_nested_array_access_chain(inner)
            {
                apply_array_write(
                    &base_name,
                    &key_chain,
                    true,
                    value_types,
                    scope,
                    ctx,
                    key_types,
                );
            }
        }
        _ => {}
    }
}

/// The scope key of the array a by-reference array function rewrites: a
/// local variable, or a property, seeded with its declared type first. A
/// property with no type to start from is left to its declaration.  An
/// offset (`$rows['tags']`) is one too, which [`write_offset_back`] stores
/// into the array holding it once the function has rewritten it.
fn by_ref_array_target<'b>(
    target: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<std::borrow::Cow<'b, str>> {
    match target {
        Expression::Variable(Variable::Direct(dv)) => {
            Some(std::borrow::Cow::Borrowed(bytes_to_str(dv.name)))
        }
        Expression::Access(Access::Property(_) | Access::StaticProperty(_)) => {
            let key = condition_facts::expr_to_subject_key(target)?;
            if !condition_facts::is_member_path_key(&key) {
                return None;
            }
            seed_synthetic_key_if_needed(&key, scope, ctx);
            (!scope.get(&key).is_empty()).then_some(std::borrow::Cow::Owned(key))
        }
        Expression::ArrayAccess(_) => {
            by_ref_offset_target(target, scope, ctx).map(std::borrow::Cow::Owned)
        }
        _ => None,
    }
}

/// The scope key of the offset `target` (`$rows['tags']`, `$map[$id]`) a
/// by-reference parameter writes, seeded with what the offset holds now.
///
/// What the parameter leaves there lands in the array holding the offset,
/// which [`write_offset_back`] stores.  `None` for anything but an offset
/// of a variable or a property.
pub(super) fn by_ref_offset_target(
    target: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<String> {
    let Expression::ArrayAccess(access) = target else {
        return None;
    };
    super::super::array_shape_writes::extract_nested_array_access_chain(access)?;
    let key = condition_facts::expr_to_subject_key(target)?;
    if !scope.contains(&key) {
        let types = resolve_rhs_with_scope(target, scope, ctx);
        if types.is_empty() {
            scope.set_untyped(&key);
        } else {
            scope.set(&key, types);
        }
    }
    Some(key)
}

/// Store what a by-reference parameter left in the offset `key` into the
/// array the offset `target` reads (see [`by_ref_offset_target`]).  Anything
/// but an offset is left alone.
pub(super) fn write_offset_back(
    target: &Expression<'_>,
    key: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Expression::ArrayAccess(access) = target else {
        return;
    };
    let types = scope.get(key).to_vec();
    if !types.is_empty() {
        process_array_key_write(access, types, scope, ctx, None);
    }
}

/// Whether the first argument of the function call `expr` is a property or
/// an offset, which the array functions taking an array by reference
/// rewrite.
pub(super) fn passes_a_property_first(expr: &Expression<'_>) -> bool {
    let Expression::Call(Call::Function(call)) = expr else {
        return false;
    };
    matches!(
        call.argument_list.arguments.first(),
        Some(Argument::Positional(arg))
            if matches!(
                arg.value,
                Expression::Access(Access::Property(_) | Access::StaticProperty(_))
                    | Expression::ArrayAccess(_)
            )
    )
}

/// Process `array_push($var, …)` and `array_unshift($var, …)`: the values
/// land in `$var` the way a `$var[] = …` append for each of them puts them
/// there, in front of the existing entries for `array_unshift()`.
///
/// Returns whether `expr` was such a call, so the by-reference pass leaves
/// the result alone instead of resetting `$var` to the parameter's `array`
/// hint.
pub(crate) fn process_array_push_call<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    use super::super::array_shape_writes::{PushedValues, apply_array_push, apply_array_unshift};

    let Expression::Call(Call::Function(call)) = expr else {
        return false;
    };
    let Expression::Identifier(ident) = call.function else {
        return false;
    };
    let name = bytes_to_str(ident.value()).trim_start_matches('\\');
    let unshift = if name.eq_ignore_ascii_case("array_push") {
        false
    } else if name.eq_ignore_ascii_case("array_unshift") {
        true
    } else {
        return false;
    };
    let mut args = call.argument_list.arguments.iter();
    let Some(Argument::Positional(target)) = args.next() else {
        return false;
    };
    if target.ellipsis.is_some() {
        return false;
    }
    let Some(base_name) = by_ref_array_target(target.value, scope, ctx) else {
        return false;
    };
    let base_name = &*base_name;
    let base_types = scope.get(base_name);
    let base_type = if base_types.is_empty() {
        PhpType::array()
    } else {
        ResolvedType::types_joined(base_types)
    };
    if !base_type
        .union_members()
        .iter()
        .all(|member| member.is_array_like())
    {
        return false;
    }

    let resolve = |value: &'b Expression<'b>| {
        let types = resolve_rhs_with_scope(value, scope, ctx);
        if types.is_empty() {
            PhpType::mixed()
        } else {
            ResolvedType::types_joined(&types)
        }
    };
    let mut values = Vec::new();
    for arg in args {
        let Argument::Positional(arg) = arg else {
            return false;
        };
        let value = resolve(arg.value);
        if arg.ellipsis.is_none() {
            values.push(PushedValues::One(value));
            continue;
        }
        // A spread of a shape adds exactly its entries; one of anything
        // else adds an unknown number of its elements.
        match value.kind() {
            TypeKind::ArrayShape(entries, _) if entries.iter().all(|entry| !entry.optional) => {
                values.extend(
                    entries
                        .iter()
                        .map(|entry| PushedValues::One(entry.value_type.clone())),
                );
            }
            _ => values.push(PushedValues::Any(
                value.iterable_element_type().unwrap_or_else(PhpType::mixed),
            )),
        }
    }

    let result = if unshift {
        apply_array_unshift(&base_type, &values, ctx.in_loop)
    } else {
        apply_array_push(&base_type, &values, ctx.in_loop)
    };
    scope.set(base_name, vec![ResolvedType::from_type_string(result)]);
    // The entries already there keep their values; the array as a whole
    // does not. `array_unshift()` renumbers the integer keys, so it does
    // not keep the entries where they were either.
    if unshift {
        scope.invalidate_rearranged_array_proofs(base_name);
        scope.forget_array_reads(base_name, ArrayRewrite::Replaced);
    } else {
        scope.invalidate_whole_value_proofs(base_name);
        scope.forget_array_reads(base_name, ArrayRewrite::Extended);
    }
    scope.note_element_write(base_name, false);
    write_offset_back(target.value, base_name, scope, ctx);
    true
}

/// Process the calls that take an array by reference and either leave its
/// value alone (`reset()`, `end()`, `next()`, `prev()` only move the
/// internal pointer) or drop one entry from an end (`array_shift()`,
/// `array_pop()`).
///
/// Returns whether `expr` was handled, so the by-reference pass does not
/// reset the variable to the parameter's `array|object` hint. A removal
/// from something that is not an array is left to that pass.
pub(crate) fn process_array_cursor_call<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    let Some((name, call)) = called_function(expr) else {
        return false;
    };
    let from_front = if is_array_pointer_function(name) {
        None
    } else if name.eq_ignore_ascii_case("array_shift") {
        Some(true)
    } else if name.eq_ignore_ascii_case("array_pop") {
        Some(false)
    } else {
        return false;
    };
    let mut args = call.argument_list.arguments.iter();
    let (Some(Argument::Positional(target)), None) = (args.next(), args.next()) else {
        return false;
    };
    if target.ellipsis.is_some()
        || !matches!(
            target.value,
            Expression::Variable(Variable::Direct(_))
                | Expression::Access(Access::Property(_) | Access::StaticProperty(_))
        )
    {
        return false;
    }
    let Some(from_front) = from_front else {
        return true;
    };
    let Some(base_name) = by_ref_array_target(target.value, scope, ctx) else {
        return false;
    };
    let base_name = &*base_name;
    let base_types = scope.get(base_name);
    if base_types.is_empty() {
        return false;
    }
    let base_type = ResolvedType::types_joined(base_types);
    if !base_type
        .union_members()
        .iter()
        .all(|member| member.is_array_like())
    {
        return false;
    }
    // The walker re-walks a loop body until it settles, and a shape that
    // loses an entry on every pass never does. A union of shapes is one of
    // them at runtime, so each loses an entry of its own.
    let result = PhpType::union_joining_shapes(
        base_type
            .union_members()
            .iter()
            .map(|member| {
                (!ctx.in_loop)
                    .then(|| {
                        super::super::array_shape_writes::apply_array_remove_end(member, from_front)
                    })
                    .flatten()
                    .unwrap_or_else(|| {
                        super::super::array_shape_writes::after_unknown_removal(member)
                    })
            })
            .collect(),
    );
    scope.set(base_name, vec![ResolvedType::from_type_string(result)]);
    scope.invalidate_rearranged_array_proofs(base_name);
    scope.forget_array_reads(base_name, ArrayRewrite::Replaced);
    write_offset_back(target.value, base_name, scope, ctx);
    true
}

/// Process the calls that sort an array in place.
///
/// Sorting reorders the entries without changing which values the array
/// holds, so the argument keeps its value type and, when it had none,
/// stays empty. The sorts that keep keys (`asort()`, `ksort()`, …) leave
/// the type alone; the ones that renumber (`sort()`, `usort()`,
/// `shuffle()`, …) make it a list of the same values. Either way a check
/// on the order (`array_key_first($a)`) no longer holds, and after a
/// renumbering neither does one on a key (`array_key_exists(1, $a)`).
///
/// Returns whether `expr` was handled, so the by-reference pass does not
/// reset the variable to the parameter's bare `array` hint.
pub(crate) fn process_array_sort_call<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    const RENUMBERING: [&str; 4] = ["sort", "rsort", "usort", "shuffle"];
    const KEY_PRESERVING: [&str; 8] = [
        "asort",
        "arsort",
        "ksort",
        "krsort",
        "uasort",
        "uksort",
        "natsort",
        "natcasesort",
    ];
    let Some((name, call)) = called_function(expr) else {
        return false;
    };
    let renumbers = if RENUMBERING.iter().any(|f| f.eq_ignore_ascii_case(name)) {
        true
    } else if KEY_PRESERVING.iter().any(|f| f.eq_ignore_ascii_case(name)) {
        false
    } else {
        return false;
    };
    let Some(Argument::Positional(target)) = call.argument_list.arguments.first() else {
        return false;
    };
    if target.ellipsis.is_some() {
        return false;
    }
    let Some(base_name) = by_ref_array_target(target.value, scope, ctx) else {
        return false;
    };
    let base_name = &*base_name;
    let rewrite = if renumbers {
        ArrayRewrite::Renumbered
    } else {
        ArrayRewrite::Reordered
    };
    let base_types = scope.get(base_name);
    // A variable of unknown type can only have been an array for the call
    // to succeed, so a renumbering sort leaves some list.
    if base_types.is_empty() || ResolvedType::types_joined(base_types).is_mixed() {
        if !renumbers {
            return false;
        }
        scope.set(
            base_name,
            vec![ResolvedType::from_type_string(PhpType::named(atom("list")))],
        );
        scope.invalidate_proofs(base_name);
        scope.forget_array_reads(base_name, rewrite);
        write_offset_back(target.value, base_name, scope, ctx);
        return true;
    }
    let joined = ResolvedType::types_joined(base_types);
    // A template narrowed to an array (`T&list<int>`) is sorted on its
    // array side, and stays the template while its keys do: always for a
    // sort that keeps them, and for a renumbering one when they already
    // ran from zero.
    let split = joined.split_array_intersection().map(|(array, rest)| {
        let keeps_template = !renumbers || array.is_known_list();
        let rest: Vec<PhpType> = rest.into_iter().cloned().collect();
        (array.clone(), keeps_template.then_some(rest))
    });
    let narrowed_template = split.is_some();
    let (base_type, template) = split.unwrap_or((joined, None));
    let set_sorted = |scope: &mut ScopeState, sorted: PhpType| {
        let sorted = match &template {
            Some(rest) => {
                PhpType::rejoin_array_intersection(sorted, &rest.iter().collect::<Vec<_>>())
            }
            None => sorted,
        };
        scope.set(base_name, vec![ResolvedType::from_type_string(sorted)]);
    };
    if !base_type
        .union_members()
        .iter()
        .all(|member| member.is_array_like())
    {
        return false;
    }
    if !renumbers || base_type.is_empty_array_shape() {
        // Reordering the entries under their keys leaves a list's keys out
        // of sequence.
        let sorted = (!renumbers)
            .then(|| unlisted_array(&base_type).or_else(|| reordered_shapes(&base_type)))
            .flatten()
            .or_else(|| narrowed_template.then(|| base_type.clone()));
        let changed = sorted.is_some();
        if let Some(sorted) = sorted {
            set_sorted(scope, sorted);
        }
        scope.invalidate_rearranged_array_proofs(base_name);
        scope.forget_array_reads(base_name, rewrite);
        if changed {
            write_offset_back(target.value, base_name, scope, ctx);
        }
        return true;
    }
    // Each alternative's values, so a union of shapes sorts into a list of
    // all of them.
    let values: Option<Vec<PhpType>> = base_type
        .union_members()
        .into_iter()
        .filter(|member| !member.is_empty_array_shape())
        .map(|member| {
            member
                .iterable_element_type()
                .or_else(|| member.is_array_like().then(PhpType::mixed))
        })
        .collect();
    let Some(values) = values else {
        return false;
    };
    let value = PhpType::join_runtime_value_types(values);
    let list = PhpType::list(value);
    let list = if base_type.is_provably_non_empty() {
        list.non_empty_array_form()
    } else {
        list
    };
    // Renumbering keeps the count, so a list made of sealed shapes holds
    // no more keys than its longest shape had entries.
    let max_entries = base_type
        .union_members()
        .into_iter()
        .map(|member| match member.kind() {
            _ if let Some(keys) = member.list_key_type() => Some(keys.union_members().len()),
            TypeKind::ArrayShape(entries, _) if member.as_unsealed_shape().is_none() => {
                Some(entries.len())
            }
            _ => None,
        })
        .try_fold(0, |max, count| Some(max.max(count?)));
    let result = match max_entries {
        Some(count) => PhpType::keyed_list(list, count),
        None => list,
    };
    set_sorted(scope, result);
    scope.invalidate_rearranged_array_proofs(base_name);
    scope.forget_array_reads(base_name, rewrite);
    write_offset_back(target.value, base_name, scope, ctx);
    true
}

/// A list sorted with its keys kept: the same keys and values, no longer
/// in sequence. `None` for anything else, a list shape included, whose
/// entries already say which value is under which key.
fn unlisted_array(ty: &PhpType) -> Option<PhpType> {
    let (name, value) = match ty.kind() {
        TypeKind::Generic(generic) => match generic.args.as_slice() {
            [value] => (&generic.name, value.clone()),
            _ => return None,
        },
        TypeKind::Named(name) => (name, PhpType::mixed()),
        _ => return None,
    };
    if !crate::php_type::is_list_name(name) {
        return None;
    }
    let keys = ty
        .list_key_type()
        .cloned()
        .unwrap_or_else(|| PhpType::int_range("0", "max"));
    let array = PhpType::generic_array(keys, value);
    Some(if name.eq_ignore_ascii_case("non-empty-list") {
        array.non_empty_array_form()
    } else {
        array
    })
}

/// The shapes of `ty` once a sort has reordered their entries under their
/// keys, which leaves the order of the keys unknown. `None` when that
/// changes nothing.
fn reordered_shapes(ty: &PhpType) -> Option<PhpType> {
    let members = ty.union_members();
    let reordered: Vec<PhpType> = members
        .iter()
        .map(|member| match member.raw_kind() {
            TypeKind::ListShape(inner) => inner.with_key_order(KeyOrder::Unknown),
            _ => member.with_key_order(KeyOrder::Unknown),
        })
        .collect();
    if reordered
        .iter()
        .zip(&members)
        .all(|(after, before)| after == *before)
    {
        return None;
    }
    Some(PhpType::union(reordered))
}

/// Process `array_splice($var, $offset, $length, $replacement)`: the
/// entries the offset and length name come out of `$var` and the
/// replacement's values go in where they were, with the int keys
/// renumbered.
///
/// Returns whether `expr` was handled, so the by-reference pass does not
/// reset the variable to the parameter's bare `array` hint.
pub(crate) fn process_array_splice_call<'b>(
    expr: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> bool {
    use crate::php_type::LiteralValue;
    use crate::type_engine::variable::array_func_rules::{SpliceLength, array_splice_leaves};

    let Some((name, call)) = called_function(expr) else {
        return false;
    };
    if !name.eq_ignore_ascii_case("array_splice") {
        return false;
    }
    let mut args: Vec<&'b Expression<'b>> = Vec::with_capacity(4);
    for arg in call.argument_list.arguments.iter() {
        let Argument::Positional(arg) = arg else {
            return false;
        };
        if arg.ellipsis.is_some() {
            return false;
        }
        args.push(arg.value);
    }
    let (Some(&target), Some(&offset_arg)) = (args.first(), args.get(1)) else {
        return false;
    };
    let Some(base_name) = by_ref_array_target(target, scope, ctx) else {
        return false;
    };
    let base_name = &*base_name;
    let base_types = scope.get(base_name);
    // A variable of unknown type can only have been an array for the call
    // to succeed.
    let base_type = if base_types.is_empty() {
        PhpType::array()
    } else {
        let joined = ResolvedType::types_joined(base_types);
        if joined.is_mixed() {
            PhpType::array()
        } else {
            joined
        }
    };
    let resolve = |value: &'b Expression<'b>| {
        let types = resolve_rhs_with_scope(value, scope, ctx);
        (!types.is_empty()).then(|| ResolvedType::types_joined(&types))
    };
    let offset =
        resolve(offset_arg).and_then(|ty| ty.as_literal().and_then(LiteralValue::parse_i64));
    let length = match args.get(2) {
        None => SpliceLength::ToEnd,
        Some(&length) => match resolve(length) {
            Some(ty) if ty.is_null() => SpliceLength::ToEnd,
            Some(ty) => ty
                .as_literal()
                .and_then(LiteralValue::parse_i64)
                .map_or(SpliceLength::Unknown, SpliceLength::Literal),
            None => SpliceLength::Unknown,
        },
    };
    // PHP casts the replacement to an array.
    let replacement = match args.get(3) {
        None => PhpType::array_shape(Vec::new()),
        Some(&replacement) => crate::type_engine::variable::rhs_resolution::array_cast_type(
            resolve_rhs_with_scope(replacement, scope, ctx),
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        ),
    };
    let Some(result) = array_splice_leaves(&base_type, offset, length, &replacement, !ctx.in_loop)
    else {
        return false;
    };
    scope.set(base_name, vec![ResolvedType::from_type_string(result)]);
    scope.invalidate_rearranged_array_proofs(base_name);
    scope.forget_array_reads(base_name, ArrayRewrite::Replaced);
    write_offset_back(target, base_name, scope, ctx);
    true
}

/// Whether `expr` calls `reset()`, `end()`, `next()` or `prev()`, which
/// take their array by reference only to move its internal pointer.
pub(crate) fn is_array_pointer_call(expr: &Expression<'_>) -> bool {
    called_function(expr).is_some_and(|(name, _)| is_array_pointer_function(name))
}

fn is_array_pointer_function(name: &str) -> bool {
    ["reset", "end", "next", "prev"]
        .iter()
        .any(|f| f.eq_ignore_ascii_case(name))
}

/// The bare name and call node of a plain `name(…)` function call.
fn called_function<'a, 'b>(expr: &'a Expression<'b>) -> Option<(&'b str, &'a FunctionCall<'b>)> {
    let Expression::Call(Call::Function(call)) = expr else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    Some((bytes_to_str(ident.value()).trim_start_matches('\\'), call))
}

/// `base` with its `null` read as the empty array a write to `null` creates:
/// `$a = null; $a[] = 'x';` leaves `array{'x'}`, as `$a = []` would.
fn auto_vivify_null(base: PhpType) -> PhpType {
    if base.is_null() {
        return PhpType::array_shape(Vec::new());
    }
    if !base.union_members().iter().any(|member| member.is_null())
        && !matches!(base.kind(), TypeKind::Nullable(_))
    {
        return base;
    }
    match base.non_null_type() {
        Some(rest) => PhpType::union(vec![rest, PhpType::array_shape(Vec::new())]),
        None => base,
    }
}

/// Merge the value of an element write into the base variable's type.
///
/// `key_chain` holds the array-access keys from outermost to innermost;
/// `append` marks a trailing `[]` past the last key. Literal-string keys
/// become shape entries, dynamic keys become generic `array<K, V>`
/// levels, and missing intermediate levels auto-vivify.
fn apply_array_write<'b>(
    base_name: &str,
    key_chain: &[&Expression<'b>],
    append: bool,
    rhs_types: Vec<ResolvedType>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    key_types: Option<&ExprTypes>,
) {
    // A keyed write with no inferable value records `mixed` so the key
    // itself still shows up in the shape. An append's value is settled once
    // the level it lands in is known (see `untyped_append_value`).
    let mut written = if rhs_types.is_empty() {
        PhpType::mixed()
    } else {
        ResolvedType::types_joined(&rhs_types)
    };
    // A property is written through with its declared type as the
    // starting point.  One with no type to start from (undeclared, or
    // reached through `__get`) is left to its declaration rather than
    // pinned to what one write put into it.
    if condition_facts::is_member_path_key(base_name) {
        seed_from_object_alias(base_name, scope);
        seed_synthetic_key_if_needed(base_name, scope, ctx);
        if scope.get(base_name).is_empty() {
            return;
        }
    }
    // The write lands on whichever value the variable holds, so every
    // alternative a branch join left behind takes it. A variable that holds
    // nothing yet auto-vivifies to an empty array. One that holds a value of
    // unknown type (an untyped parameter, say) may already be an array with
    // other keys, which a plain `array` base keeps open.
    let base_type = match scope.get(base_name) {
        [] if scope.contains(base_name) => PhpType::array(),
        [] => PhpType::array_shape(Vec::new()),
        base_types => auto_vivify_null(ResolvedType::types_joined(base_types)),
    };

    // If the base variable is an object (e.g. SplObjectStorage, ArrayAccess),
    // array-access syntax invokes offsetSet, not actual array mutation.
    // Preserve the original object type instead of overwriting it with an array shape.
    // A read of the same offset is still taken to return what was written,
    // the same assumption an `===` check on that read narrows under.
    if base_type.is_object_like() && !base_type.is_array_like() {
        forget_overwritten_offsets(base_name, key_chain, append, scope);
        if !append {
            overwrite_written_offset(base_name, key_chain, rhs_types, scope);
        }
        return;
    }

    // If the base variable is a string, bracket-indexed assignment
    // (`$str[0] = 'z'`) modifies the string in-place — the variable
    // remains a string, it does NOT become an array.
    if base_type.is_string_subtype() {
        scope.set(
            base_name,
            vec![ResolvedType::from_type_string(PhpType::string())],
        );
        scope.invalidate_proofs(base_name);
        return;
    }

    // The subject each segment writes into: `$a`, then `$a[$k]`, and so on.
    // `None` once a segment is not one a subject key can spell.
    let subjects: Vec<Option<String>> = (0..=key_chain.len())
        .map(|depth| array_write_synthetic_key(base_name, &key_chain[..depth]))
        .collect();
    let mut write_keys = array_write_keys(key_chain, &subjects, scope, ctx, key_types);
    if append && rhs_types.is_empty() {
        let Some(value) =
            super::super::array_shape_writes::untyped_append_value(&base_type, &write_keys)
        else {
            return;
        };
        written = value;
    }
    if append {
        write_keys.push(super::super::array_shape_writes::ArrayWriteKey::Append);
    }

    let merged = super::super::array_shape_writes::merge_nested_array_write(
        &base_type,
        &write_keys,
        &written,
        ctx.in_loop,
    );
    let merged = if keeps_list_after_write(base_name, &base_type, key_chain, &write_keys, scope) {
        merged
            .iterable_element_type()
            .map(|element| PhpType::list(element).non_empty_array_form())
            .unwrap_or(merged)
    } else {
        merged
    };
    scope.set_element_written(
        base_name,
        vec![ResolvedType::from_type_string(merged)],
        &write_keys,
        &[ResolvedType::from_type_string(written.clone())],
    );
    note_element_write(base_name, &subjects, &write_keys, append, scope);
    update_offsets_the_write_may_reach(&subjects, &write_keys, &written, ctx.in_loop, scope);
    forget_proofs_about_written_values(base_name, key_chain, append, scope);
    scope.forget_array_reads(base_name, ArrayRewrite::Extended);

    update_written_through_offsets(
        base_name,
        key_chain,
        &write_keys,
        &written,
        ctx.in_loop,
        scope,
    );
    remember_written_through_offsets(
        &subjects,
        &base_type,
        &write_keys,
        &written,
        ctx.in_loop,
        scope,
    );
    if !append {
        overwrite_written_offset(base_name, key_chain, rhs_types, scope);
    }
    if condition_facts::is_member_path_key(base_name) {
        super::property_writes::propagate_property_write(base_name, scope, ctx);
    }
}

/// Give the property path `key`, when the scope knows nothing of it, what
/// the same property holds read through another name certainly holding the
/// object: after `$a->v = []; $c = $a;`, a write into `$c->v` starts from
/// `[]`, not from the declared type.
fn seed_from_object_alias(key: &str, scope: &mut ScopeState) {
    if scope.object_aliases.is_none() || scope.contains(key) {
        return;
    }
    let known = scope
        .object_aliases_of(key)
        .into_iter()
        .find_map(|(alias, certain)| {
            (certain && scope.contains(&alias)).then(|| scope.get(&alias).to_vec())
        });
    if let Some(types) = known {
        scope.set(key, types);
    }
}

/// Record each offset a write went through under a dynamic key
/// (`$rows[$id]` of `$rows[$id]['tags'][] = $tag`) as holding what the
/// write left there, the way PHPStan remembers every `$a[$k]` an assignment
/// goes through. A read of the offset then gives that entry rather than any
/// entry the array holds, and a later write through the same key finds the
/// entry there, built by this one (see [`ScopeState::record_built_entry`]).
/// An offset the scope holds already, which a check may have proven set,
/// was brought up to date by [`update_written_through_offsets`].
///
/// `subjects` and `base` are what [`apply_array_write`] wrote through, as it
/// was before the write.
fn remember_written_through_offsets(
    subjects: &[Option<String>],
    base: &PhpType,
    write_keys: &[super::super::array_shape_writes::ArrayWriteKey],
    written: &PhpType,
    in_loop: bool,
    scope: &mut ScopeState,
) {
    let unrecorded: Vec<&str> = (0..write_keys.len().saturating_sub(1))
        .filter(|&depth| {
            matches!(
                write_keys[depth],
                super::super::array_shape_writes::ArrayWriteKey::Keyed { .. }
            )
        })
        .filter_map(|depth| subjects.get(depth + 1)?.as_deref())
        .filter(|subject| !scope.contains(subject))
        .collect();
    if unrecorded.is_empty() {
        return;
    }
    let entries = super::super::array_shape_writes::written_through_entries(
        base, write_keys, written, in_loop,
    );
    for (depth, entry) in entries.into_iter().enumerate() {
        if let Some(entry) = entry
            && let Some(Some(subject)) = subjects.get(depth + 1)
            && unrecorded.contains(&subject.as_str())
        {
            scope.set(subject, vec![ResolvedType::from_type_string(entry)]);
            scope.record_built_entry(subject);
        }
    }
}

/// The keys an element write through `key_chain` lands on, evaluated in
/// `scope`. `subjects` holds the subject key each segment writes into, as
/// [`apply_array_write`] spells them out, or nothing when the caller has no
/// use for knowing which entries already exist.
///
/// A segment writes an entry the array already has when its key variable
/// is one a `foreach` over the array bound, or when a check proved the
/// element it names holds a value (`isset($list[$i])`, or `$i` below
/// `count($list)`), which PHPStan calls a write to an existing offset.
pub(crate) fn array_write_keys(
    key_chain: &[&Expression<'_>],
    subjects: &[Option<String>],
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    key_types: Option<&ExprTypes>,
) -> Vec<super::super::array_shape_writes::ArrayWriteKey> {
    key_chain
        .iter()
        .enumerate()
        .map(|(depth, idx)| {
            match super::super::array_shape_writes::extract_array_key_for_shape(idx) {
                Some(key) => super::super::array_shape_writes::ArrayWriteKey::Shape(key),
                None => {
                    let index_types = resolve_rhs_with_types(idx, scope, ctx, key_types);
                    let key_type =
                        super::super::array_shape_writes::infer_array_key_type(idx, &index_types);
                    let literal_slot =
                        match super::super::array_shape_writes::literal_write_key(&key_type) {
                            Some(Ok(key)) => {
                                return super::super::array_shape_writes::ArrayWriteKey::Shape(key);
                            }
                            Some(Err(slot)) => Some(slot),
                            None => None,
                        };
                    let element = subjects.get(depth + 1).and_then(Option::as_deref);
                    let built = element.is_some_and(|element| {
                        holds_proven_entry(element, scope) && scope.is_built_entry(element)
                    });
                    super::super::array_shape_writes::ArrayWriteKey::Keyed {
                        key_type,
                        slot: super::super::array_shape_writes::extract_array_write_index(idx)
                            .or(literal_slot),
                        existing: built
                            || is_existing_key_write(
                                subjects.get(depth).and_then(Option::as_deref),
                                idx,
                                scope,
                            )
                            || element.is_some_and(|element| holds_proven_entry(element, scope)),
                        built,
                    }
                }
            }
        })
        .collect()
}

/// Bring the offsets recorded under another key that a write may have
/// landed on up to date.
///
/// A key whose value is not known may be any key of its type, including
/// one recorded under another spelling: after `$a["x"] = 1`, a write to
/// `$a[$k]` with a string `$k` may replace `$a["x"]`, and after `$i[$k] =
/// 1`, a write to `$i["x"]` may replace `$i[$k]`. Each such offset holds
/// what it held or what the write left there, which keeps an entry a check
/// proved present known to be there. One holding something other than an
/// array, which a write below it may not land in the way it lands in an
/// array, is dropped, and so is everything recorded below the offset. An
/// offset whose key the write's key cannot be (`$a["x"]` under a
/// `numeric-string` key) stays. `subjects` and `write_keys` are what
/// [`apply_array_write`] wrote through.
fn update_offsets_the_write_may_reach(
    subjects: &[Option<String>],
    write_keys: &[super::super::array_shape_writes::ArrayWriteKey],
    written: &PhpType,
    in_loop: bool,
    scope: &mut ScopeState,
) {
    use super::super::array_shape_writes::{
        ArrayWriteKey, key_may_name, keys_may_coincide, merge_nested_array_write,
    };
    if scope.locals.compound_keys().next().is_none() {
        return;
    }
    // Each offset reached, with what it holds now, or `None` to drop it.
    let mut reached: Vec<(String, Option<PhpType>)> = Vec::new();
    for (depth, write_key) in write_keys.iter().enumerate() {
        let Some(Some(level)) = subjects.get(depth) else {
            break;
        };
        let written_segment = subjects
            .get(depth + 1)
            .and_then(Option::as_deref)
            .and_then(|subject| subject.strip_prefix(level.as_str()))
            .and_then(leading_bracket_segment);
        for key in scope.locals.compound_keys() {
            let Some(segment) = key
                .strip_prefix(level.as_str())
                .and_then(leading_bracket_segment)
            else {
                continue;
            };
            if Some(segment) == written_segment {
                continue;
            }
            let recorded_key = match condition_facts::bracket_segment_literal(segment) {
                Some(literal) => Some(Err(literal)),
                None => {
                    let held = scope.get(segment);
                    (!held.is_empty()).then(|| Ok(ResolvedType::types_joined(held)))
                }
            };
            let may_reach = match (write_key, recorded_key) {
                // An append adds a key the array did not hold, so no entry
                // recorded as holding a value is the one it writes.
                (ArrayWriteKey::Append, _) => false,
                (_, None) => true,
                (ArrayWriteKey::Shape(_), Some(Err(_))) => false,
                (ArrayWriteKey::Shape(written), Some(Ok(recorded))) => {
                    key_may_name(&recorded, written)
                }
                (ArrayWriteKey::Keyed { key_type, .. }, Some(Err(literal))) => {
                    key_may_name(key_type, literal)
                }
                (ArrayWriteKey::Keyed { key_type, .. }, Some(Ok(recorded))) => {
                    keys_may_coincide(key_type, &recorded)
                }
            };
            if !may_reach {
                continue;
            }
            // Only the offset itself, `$a[$k]`, not one below it.
            let is_offset = key.len() == level.len() + segment.len() + 2;
            let held = scope.get(key);
            let rest = &write_keys[depth + 1..];
            let updated = (is_offset && !held.is_empty())
                .then(|| ResolvedType::types_joined(held))
                .and_then(|held| {
                    let landed = if rest.is_empty() {
                        written.clone()
                    } else if held
                        .union_members()
                        .iter()
                        .all(|member| is_plain_array(member))
                    {
                        merge_nested_array_write(&held, rest, written, in_loop)
                    } else {
                        return None;
                    };
                    Some(PhpType::join_runtime_value_types(vec![held, landed]))
                });
            reached.push((key.to_string(), updated));
        }
    }
    for (key, updated) in reached {
        match updated {
            Some(updated) => {
                scope.invalidate_proofs(&key);
                scope.set(&key, vec![ResolvedType::from_type_string(updated)]);
            }
            None => scope.remove(&key),
        }
    }
}

/// The text inside the bracket group `rest` starts with: `$k` for
/// `[$k]["y"]`. Brackets nest (`[$b["k"]]`) and a literal key may hold one,
/// so the scan tracks depth and quoting.
fn leading_bracket_segment(rest: &str) -> Option<&str> {
    if !rest.starts_with('[') {
        return None;
    }
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (index, byte) in rest.bytes().enumerate() {
        if quoted {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[1..index]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Drop the proofs an element write made stale: the ones about the array
/// and each offset on the way down to the element, which all hold a
/// different value now, and every one about the element it replaced.
fn forget_proofs_about_written_values(
    base_name: &str,
    key_chain: &[&Expression<'_>],
    append: bool,
    scope: &mut ScopeState,
) {
    scope.invalidate_whole_value_proofs(base_name);
    let changed = if append {
        key_chain.len()
    } else {
        key_chain.len().saturating_sub(1)
    };
    for depth in 1..=changed {
        let Some(level) = array_write_synthetic_key(base_name, &key_chain[..depth]) else {
            return;
        };
        scope.invalidate_whole_value_proofs(&level);
    }
    if !append && let Some(written) = array_write_synthetic_key(base_name, key_chain) {
        scope.invalidate_proofs(&written);
    }
}

/// Drop the synthetic offset keys a write made stale.
///
/// A write below an offset changes what that offset holds, so a key
/// recorded for it (`$a["d"]`, by an earlier `$a["d"] = [...]`) would be
/// read back instead of the updated slot in `$a`'s own type. An append
/// changes the offset it appends to the same way. And a write that
/// replaces an offset outright takes every key recorded below it
/// (`$a["d"]["e"]`) with the old value.
fn forget_overwritten_offsets(
    base_name: &str,
    key_chain: &[&Expression<'_>],
    append: bool,
    scope: &mut ScopeState,
) {
    let changed = if append {
        key_chain.len()
    } else {
        key_chain.len().saturating_sub(1)
    };
    for depth in 1..=changed {
        if let Some(prefix) = array_write_synthetic_key(base_name, &key_chain[..depth])
            && scope.contains(&prefix)
        {
            scope.remove(&prefix);
        }
    }
    if !append && let Some(written) = array_write_synthetic_key(base_name, key_chain) {
        scope.invalidate_dependent_keys(&written);
    }
}

/// Bring the synthetic offset keys an array write went through up to date.
///
/// A write below an offset changes what that offset holds, so a key
/// recorded for it (`$meta[$k]`, by an earlier `$meta[$k] = []`) takes the
/// same write, the way the variable at the base does: after
/// `$meta[$k][] = $v` it holds a list. Dropping it instead would leave the
/// read to the base's element type, which pools every entry together, and
/// a loop joining its next pass with the state before it would find the
/// key on one side only and keep the stale `array{}`. An append changes the
/// offset it appends to the same way. A key that holds something other than
/// an array is dropped, since the write may not land in it the way it lands
/// in an array. A write that replaces an offset outright takes every key
/// recorded below it (`$a["d"]["e"]`) with the old value.
fn update_written_through_offsets(
    base_name: &str,
    key_chain: &[&Expression<'_>],
    write_keys: &[super::super::array_shape_writes::ArrayWriteKey],
    written: &PhpType,
    in_loop: bool,
    scope: &mut ScopeState,
) {
    let append = matches!(
        write_keys.last(),
        Some(super::super::array_shape_writes::ArrayWriteKey::Append)
    );
    let changed = if append {
        key_chain.len()
    } else {
        key_chain.len().saturating_sub(1)
    };
    for depth in 1..=changed {
        let Some(prefix) = array_write_synthetic_key(base_name, &key_chain[..depth]) else {
            continue;
        };
        if !scope.contains(&prefix) {
            continue;
        }
        let held = scope.get(&prefix);
        let held = (!held.is_empty())
            .then(|| ResolvedType::types_joined(held))
            .filter(|held| {
                held.union_members()
                    .iter()
                    .all(|member| is_plain_array(member))
            });
        match held {
            Some(held) => {
                let updated = super::super::array_shape_writes::merge_nested_array_write(
                    &held,
                    &write_keys[depth..],
                    written,
                    in_loop,
                );
                scope.set(&prefix, vec![ResolvedType::from_type_string(updated)]);
            }
            None => scope.remove(&prefix),
        }
    }
    if !append && let Some(written) = array_write_synthetic_key(base_name, key_chain) {
        scope.invalidate_dependent_keys(&written);
    }
}

/// Whether writing the integer key `key_chain` names into the list `base`
/// leaves it a list.
///
/// A write to an integer key a list may not have breaks its key order in
/// general. Index `0` cannot, nor index `1` of a non-empty list, and neither
/// can an index the list is known to hold or one just past it: the write
/// overwrites an entry or extends the list by one. A condition such as
/// `isset($list[$i])` records what it proved under the offset's own key, so
/// a later write to `$list[$i]` or `$list[$i + 1]` finds it there.
fn keeps_list_after_write(
    base_name: &str,
    base: &PhpType,
    key_chain: &[&Expression<'_>],
    write_keys: &[super::super::array_shape_writes::ArrayWriteKey],
    scope: &ScopeState,
) -> bool {
    let ([index], [super::super::array_shape_writes::ArrayWriteKey::Keyed { slot, .. }]) =
        (key_chain, write_keys)
    else {
        return false;
    };
    let non_empty = match base.kind() {
        TypeKind::Generic(generic) if generic.args.len() == 1 => match generic.name.as_str() {
            "list" => false,
            "non-empty-list" => true,
            _ => return false,
        },
        _ => return false,
    };
    let known = |key: Option<String>| key.is_some_and(|key| holds_proven_entry(&key, scope));
    let is_one = |expr: &Expression<'_>| matches!(expr, Expression::Literal(Literal::Integer(one)) if one.value == Some(1));
    // A call to one of `names` handed the list itself as its argument at
    // `position`.
    let reads_list_at = |expr: &Expression<'_>, names: &[&str], position: usize| {
        called_function(expr).is_some_and(|(name, call)| {
            names.iter().any(|n| n.eq_ignore_ascii_case(name))
                && matches!(
                    call.argument_list.arguments.get(position),
                    Some(Argument::Positional(arg))
                        if matches!(arg.value, Expression::Variable(Variable::Direct(dv))
                            if bytes_to_str(dv.name) == base_name)
                )
        })
    };
    let reads_list = |expr: &Expression<'_>, names: &[&str]| reads_list_at(expr, names, 0);
    let previous = match (slot, index) {
        (Some(slot), _) => slot
            .checked_sub(1)
            .map(|previous| format!("{base_name}[\"{previous}\"]")),
        (None, Expression::Binary(binary))
            if matches!(binary.operator, BinaryOperator::Addition(_)) =>
        {
            if is_one(binary.rhs) {
                array_write_synthetic_key(base_name, &[binary.lhs])
            } else if is_one(binary.lhs) {
                array_write_synthetic_key(base_name, &[binary.rhs])
            } else {
                None
            }
        }
        _ => None,
    };
    let index = crate::parser::unwrap_parens(index);
    // The list's own length is the index an append writes, one less is its
    // last entry, `array_key_first()`/`array_key_last()` of a non-empty list
    // name an entry, and `array_search()` finds one or gives `false`, which
    // writes index `0`.
    let derived = reads_list(index, &["count", "sizeof"])
        || reads_list_at(index, &["array_search"], 1)
        || (non_empty && reads_list(index, &["array_key_first", "array_key_last"]))
        || (non_empty
            && matches!(index, Expression::Binary(binary)
                if matches!(binary.operator, BinaryOperator::Subtraction(_))
                    && is_one(binary.rhs)
                    && reads_list(binary.lhs, &["count", "sizeof"])));
    *slot == Some(0)
        || (*slot == Some(1) && non_empty)
        || derived
        || known(array_write_synthetic_key(base_name, key_chain))
        || known(previous)
}

/// Whether the scope holds a value for the element key `key` (`$list[$i]`)
/// that rules `null` out, which only an entry the array has can hold: a
/// read of a missing one gives `null`, and a failed `isset()` narrows the
/// key to it.
fn holds_proven_entry(key: &str, scope: &ScopeState) -> bool {
    let held = scope.get(key);
    !held.is_empty() && held.iter().all(|held| !held.type_string.accepts_null())
}

/// Whether `ty` is an array a write lands in as an element write, rather
/// than something that may be an object (`iterable`) or not an array at all.
fn is_plain_array(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Array(_) | TypeKind::ArrayShape(..) => true,
        TypeKind::Named(name) => matches!(
            name.as_str(),
            "array" | "list" | "non-empty-array" | "non-empty-list"
        ),
        TypeKind::Generic(generic) => matches!(
            generic.name.as_str(),
            "array" | "list" | "non-empty-array" | "non-empty-list"
        ),
        _ => false,
    }
}

/// Whether the index `idx` writing into `subject` is a variable holding a
/// key the array is known to have.
fn is_existing_key_write(subject: Option<&str>, idx: &Expression<'_>, scope: &ScopeState) -> bool {
    let (Some(subject), Expression::Variable(Variable::Direct(dv))) = (subject, idx) else {
        return false;
    };
    scope.is_existing_key(subject, bytes_to_str(dv.name))
}

/// Drop the key facts an element write invalidated: each level it added a
/// key to no longer holds the same keys as anything else, and the value it
/// replaced says nothing about the keys it held before.
fn note_element_write(
    base_name: &str,
    subjects: &[Option<String>],
    write_keys: &[super::super::array_shape_writes::ArrayWriteKey],
    append: bool,
    scope: &mut ScopeState,
) {
    if scope.key_facts.is_none() {
        return;
    }
    let depth = write_keys.len() - usize::from(append);
    for (level, key) in write_keys.iter().enumerate() {
        let adds_key = !matches!(
            key,
            super::super::array_shape_writes::ArrayWriteKey::Keyed { existing: true, .. }
        );
        if !adds_key {
            continue;
        }
        match subjects.get(level).cloned().flatten() {
            Some(subject) => scope.note_element_write(&subject, false),
            None => {
                scope.note_element_write(base_name, true);
                return;
            }
        }
    }
    if !append {
        match subjects.get(depth).cloned().flatten() {
            Some(subject) => scope.note_element_write(&subject, true),
            None => scope.note_element_write(base_name, true),
        }
    }
}

/// Record the value a keyed write stored as the type of the offset it
/// targets.
///
/// A keyed write is authoritative for the element it targets, so it
/// must overwrite any synthetic scope key (`$tmp[$key]`, `$a["x"]`)
/// narrowing left behind for that same subject. Left stale, a
/// narrowed-to-null entry from an `isset`/`!isset` guard survives past
/// the write that just proved the key present, and resurfaces when
/// this branch's scope merges back with one where the key was proven
/// present a different way — see `apply_null_narrowing_truthy`'s
/// `extract_not_isset_vars` arm, which narrows the synthetic key to
/// null before the guarded body ever runs. An append (`$var[] = …`)
/// has no addressable key to overwrite, so callers skip it.
fn overwrite_written_offset(
    base_name: &str,
    key_chain: &[&Expression<'_>],
    rhs_types: Vec<ResolvedType>,
    scope: &mut ScopeState,
) {
    if let Some(key) = array_write_synthetic_key(base_name, key_chain) {
        // `rhs_types`, not a flattened `PhpType`: the shape merge's plain
        // type string drops the `class_info` a member-access completion on
        // the synthetic key (`$result["user"]->`) needs.
        let synthetic_types = if rhs_types.is_empty() {
            vec![ResolvedType::from_type_string(PhpType::mixed())]
        } else {
            rhs_types
        };
        scope.set(&key, synthetic_types);
    }
}

/// Render the synthetic scope key a keyed write targets, matching the key
/// text [`condition_facts::expr_to_subject_key`] builds for a read of the same
/// subject (`$tmp[$key]`, `$a["x"][$i]`), so a write can find and
/// overwrite whatever narrowing recorded under that key.
pub(super) fn array_write_synthetic_key(
    base_name: &str,
    key_chain: &[&Expression<'_>],
) -> Option<String> {
    let mut key = base_name.to_string();
    for index in key_chain {
        if let Some(literal) = condition_facts::array_index_literal_key(index) {
            key.push_str("[\"");
            key.push_str(&literal);
            key.push_str("\"]");
        } else {
            let index_key = condition_facts::array_index_key(index)?;
            // `expr_to_subject_key`'s `array_access_subject_key` only
            // renders a non-literal index that reads a variable
            // (`contains('$')`); an index that writes, concatenates, or
            // compares is not the same subject a read of it renders, so
            // there is no synthetic key to find.
            if !index_key.contains('$') {
                return None;
            }
            key.push('[');
            key.push_str(&index_key);
            key.push(']');
        }
    }
    Some(key)
}
