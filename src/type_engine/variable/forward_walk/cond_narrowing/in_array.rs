use super::*;

use super::enum_cases::{narrow_to_enum_cases, subtract_enum_cases};
use crate::class_lookup::Fqn;

/// Apply `array_key_exists('k', $arr)` narrowing to an array shape's
/// optional key.
///
/// A shape's optional key reads as `T|null`, because the key may be
/// absent.  `array_key_exists` proves it is present, so the read is
/// plain `T` — the same refinement `isset()` gets, minus the extra proof
/// that the value itself is not null:
///
/// ```php
/// /** @param array{a?: array<int,string>} $shape */
/// if (array_key_exists('a', $shape)) {
///     return $shape['a']; // array<int,string>, not ?array<int,string>
/// }
/// ```
///
/// The key may be written as a literal or held in a variable whose type is
/// one.  `inverted` selects the polarity the caller establishes, so an
/// `if (!array_key_exists('a', $shape)) { return; }` guard refines its
/// fall-through.  In the direction that proves the key absent, an
/// optional entry is dropped from the shape.
pub(crate) fn apply_array_key_exists_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inverted: bool,
) {
    for operand in collect_and_chain_operands(condition) {
        let Some((array_expr, key_expr, negated)) = array_key_exists_target(operand) else {
            continue;
        };
        let Some(base_key) = condition_facts::expr_to_subject_key(array_expr) else {
            continue;
        };
        narrow_key_existence(&base_key, key_expr, negated == inverted, scope, ctx);
    }
}

/// Narrow the way PHPUnit's `assertArrayHasKey($key, $array)` (`present`)
/// or `assertArrayNotHasKey()` proves it, which is the
/// `array_key_exists($key, $array)` the assertion stands for.
pub(crate) fn apply_array_key_assertion(
    key_expr: &Expression<'_>,
    array_expr: &Expression<'_>,
    present: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if let Some(base_key) = condition_facts::expr_to_subject_key(array_expr) {
        narrow_key_existence(&base_key, key_expr, present, scope, ctx);
    }
    if present {
        narrow_key(array_expr, key_expr, false, scope, ctx);
    }
}

/// Refine `base_key`'s shape by whether it holds the key `key_expr` names.
fn narrow_key_existence(
    base_key: &str,
    key_expr: &Expression<'_>,
    present: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    // A property or static-property subject (`$this->excludePaths`)
    // is not a tracked local, so its type has to be brought into the
    // scope before it can be refined.
    seed_synthetic_key_if_needed(base_key, scope, ctx);
    let Some(key_name) = constant_array_key(key_expr, scope) else {
        // Whatever the key is, an array holding it is not empty: the
        // `[]` a loop's first pass carries cannot reach this branch,
        // so a read of the key does not see the `null` it would give.
        if present {
            refine_non_empty_in_scope(base_key, EmptyValue::Array, scope, ctx);
            record_proven_offset(base_key, key_expr, scope, ctx);
        }
        return;
    };
    drop_shapes_contradicting_key(base_key, &key_name, present, scope);
    if !present {
        mark_array_shape_key_absent(base_key, &key_name, scope);
        return;
    }
    mark_array_shape_key_present(base_key, &key_name, scope);
    mark_key_present_on_open_arrays(base_key, &key_name, scope);
    // A generic array the key could not be recorded on is not empty either.
    refine_non_empty_in_scope(base_key, EmptyValue::Array, scope, ctx);
    // Seed the element key after the shape is refined, so an offset
    // read consulting it sees the present-key type rather than the
    // optional one it would have resolved a moment earlier.
    let element_key = format!("{base_key}[\"{key_name}\"]");
    seed_synthetic_key_if_needed(&element_key, scope, ctx);
    scope.prove_offset(&element_key);
    // An array read from another array's entry (`$a['sub']`) proves that
    // entry is there and holds what the check left of it.
    write_offset_into_enclosing_shapes(base_key, scope, ctx);
}

/// Record that the array `base_key` holds an entry under the key `key_expr`
/// names, which a check proved without saying what the entry holds.
///
/// The element takes the array's value type, the way an `isset()` on it
/// leaves it, and a key variable becomes one the array has, so a write
/// through it replaces an entry instead of adding one: the list
/// `array_key_exists($k, $list)` or `$k < count($list)` checked stays a list
/// when `$list[$k]` is written.
pub(super) fn record_proven_offset(
    base_key: &str,
    key_expr: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    if let Expression::Variable(Variable::Direct(dv)) = unwrap_parens(key_expr) {
        scope.record_existing_key(base_key, bytes_to_str(dv.name));
    }
    if let Some(element_key) = array_write_synthetic_key(base_key, &[unwrap_parens(key_expr)]) {
        seed_synthetic_key_if_needed(&element_key, scope, ctx);
        scope.prove_offset(&element_key);
    }
}

/// Apply `in_array($var, $haystack, true)` narrowing.
///
/// When `inverted` is false (truthy branch / while body), the variable is
/// narrowed to the haystack's element type (inclusion).  When `inverted` is
/// true (else branch / guard clause inverse), the variable is narrowed by
/// excluding the values the haystack's type says it holds
/// ([`values_held_by`]), not the element type.
pub(crate) fn apply_in_array_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inverted: bool,
) {
    // Unwrap parentheses and detect negation.
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);

    // Most conditions make no such call, so the keys are only looked up for
    // one that does.
    if !condition_facts::is_in_array_call(inner) {
        return;
    }
    let scope_resolver = scope.snapshot_resolver();

    // Check every variable the condition names as the potential needle.
    let var_names = scope_keys_named_by(condition, scope);
    for var_name in &var_names {
        if let Some(haystack_expr) = condition_facts::try_extract_in_array(inner, var_name) {
            let Some(haystack) = resolve_in_array_haystack_type_fw(haystack_expr, scope, ctx)
            else {
                continue;
            };

            // Determine whether to include or exclude:
            // - truthy + positive  → include (var IS in haystack)
            // - truthy + negated   → exclude (var is NOT in haystack)
            // - inverse + positive → exclude
            // - inverse + negated  → include
            let should_exclude = inverted ^ negated;

            let mut results = scope.get(var_name).to_vec();

            if should_exclude {
                let (cases, held): (Vec<PhpType>, Vec<PhpType>) = values_held_by(&haystack)
                    .into_iter()
                    .partition(|value| value.as_enum_case().is_some());
                // An enum case is ruled out the way `!==` rules it out, which
                // also breaks a whole-enum needle into the cases left.
                if !cases.is_empty()
                    && let Some(cases) = enum_case_values(&cases, ctx)
                {
                    subtract_enum_cases(var_name, &cases, scope, ctx);
                    results = scope.get(var_name).to_vec();
                }
                if held.is_empty() {
                    continue;
                }
                // Strict equality is a proof about the value, so failing it
                // rules out every alternative a held value accounts for:
                // `!in_array($doc, [null, ''], true)` leaves a `?string`
                // needle holding `string`.  A needle that is nothing but
                // held values is in a branch that cannot run, so it holds
                // `never` there.
                let had_types = !results.is_empty();
                results = results
                    .into_iter()
                    .filter_map(|mut rt| {
                        for value in &held {
                            rt.type_string = strip_literal_from_type(&rt.type_string, value)?;
                        }
                        Some(rt)
                    })
                    .collect();
                if had_types && results.is_empty() {
                    if held.iter().any(PhpType::is_null) {
                        mark_exhausted(var_name, scope);
                    } else {
                        mark_exhausted_unless_missing(var_name, scope);
                    }
                    continue;
                }
            } else {
                let Some(element_type) = haystack.iterable_element_type() else {
                    continue;
                };
                // A needle with no type yet (an untyped parameter) could be
                // anything, which is what a `mixed` one says.
                if results.is_empty() {
                    results.push(ResolvedType::from_type_string(PhpType::mixed()));
                }
                // A haystack of enum cases narrows the needle to those cases,
                // the way `===` against each of them would.
                if let Some(cases) = enum_case_values(element_type.union_members(), ctx) {
                    narrow_to_enum_cases(var_name, cases, scope, ctx);
                    continue;
                }
                // An element that could be anything could be an object of
                // any class, so it proves nothing about the class layer
                // either: `narrow_value_by_element` draws the same line for
                // the declared type.
                if element_type.contains_mixed() || element_type.is_untyped() {
                    continue;
                }
                let var_ctx = build_var_ctx(var_name, ctx, &scope_resolver);
                // An element of one class, or of an intersection of them,
                // proves what `instanceof` against each of those classes
                // proves: the needle is still what it was, and is each of
                // them too.
                if let Some(checks) = element_class_checks(&element_type, &var_ctx) {
                    for (i, checked) in checks.into_iter().enumerate() {
                        let shape = CheckShape {
                            intersected: false,
                            allow_string: false,
                            exact: false,
                            conjoined: i > 0,
                        };
                        commit_instanceof_narrowing(
                            var_name,
                            checked,
                            shape,
                            scope,
                            ctx,
                            &scope_resolver,
                        );
                    }
                    continue;
                }
                // An element that can hold an object yet names no class
                // that loads (`object`, an unknown class) may be an
                // ancestor of the needle's classes, so they stay.
                let every_object_element_loads =
                    element_type.union_members().into_iter().all(|member| {
                        !member.is_object_like()
                            || !condition_facts::resolve_narrowing_target(member, &var_ctx)
                                .is_empty()
                    });
                if every_object_element_loads {
                    // The class layer concludes the needle is one of the
                    // element's classes, which would rule out a `string`
                    // alternative an element type of `Foo|string` admits.
                    // The entries with no class are narrowed by value
                    // below instead.
                    let (mut classless, mut classed): (Vec<_>, Vec<_>) =
                        results.into_iter().partition(|rt| rt.class_info.is_none());
                    // A `mixed` needle could have been any of the elements:
                    // the class layer brings in the ones that name a class,
                    // and the rest are added back below.
                    let had_mixed = classless.iter().any(|rt| rt.type_string.is_mixed());
                    classless.retain(|rt| !rt.type_string.is_mixed());
                    if !classed.is_empty() || had_mixed {
                        ResolvedType::apply_narrowing(&mut classed, |classes| {
                            condition_facts::apply_instanceof_inclusion(
                                &element_type,
                                false,
                                &var_ctx,
                                classes,
                            )
                        });
                    }
                    results = classed;
                    results.extend(classless);
                    if had_mixed {
                        let values: Vec<PhpType> = element_type
                            .union_members()
                            .into_iter()
                            .filter(|member| !member.is_object_like())
                            .cloned()
                            .collect();
                        if !values.is_empty() {
                            ResolvedType::extend_unique(
                                &mut results,
                                vec![ResolvedType::from_type_string(PhpType::union(values))],
                            );
                        }
                    }
                }
                // `apply_narrowing` works on the class layer, so a needle
                // with no class behind it (`?string`, `int|string`) comes
                // back untouched.  Strict equality against the haystack's
                // elements is a proof about the value, so it narrows the
                // declared type too.
                for rt in results.iter_mut() {
                    if rt.class_info.is_none()
                        && let Some(narrowed) =
                            narrow_value_by_element(&rt.type_string, &element_type)
                    {
                        rt.type_string = narrowed;
                    }
                }
                // A `null` the needle carries as an entry of its own is
                // ruled out by an element type that holds no `null`, the
                // same as one inside a `?string` entry is.
                if !element_type.accepts_null()
                    && results.iter().any(|rt| !rt.type_string.is_null())
                {
                    results.retain(|rt| !rt.type_string.is_null());
                }
            }

            if !results.is_empty() {
                scope.set(var_name, results);
            }
        }
    }
}

/// The `instanceof` checks a strict `in_array()` against haystack elements
/// of `element_type` amounts to, one per class the element is: a single
/// class name, or every part of an intersection of them.  `None` when the
/// element is anything else (a union, a generic, a scalar) or names a class
/// that does not load.
fn element_class_checks(
    element_type: &PhpType,
    var_ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<Vec<ResolvedType>>> {
    let parts: Vec<&PhpType> = match element_type.kind() {
        TypeKind::Named(_) => vec![element_type],
        TypeKind::Intersection(parts) => parts.iter().collect(),
        _ => return None,
    };
    parts
        .into_iter()
        .map(|part| {
            if !matches!(part.kind(), TypeKind::Named(_)) || part.is_keyword() {
                return None;
            }
            let mut checked = Vec::new();
            condition_facts::include_instance_of(part, false, var_ctx, &mut checked);
            (!checked.is_empty() && !narrowed_to_unloadable_class(&checked)).then_some(checked)
        })
        .collect()
}

/// Apply what a failed `in_array()` proves about its haystack: when the
/// needle is one value, no entry of the haystack holds it.
///
/// `!in_array(null, $data, true)` leaves an `array{string, ?string}` as
/// `array{string, string}`.  A loose comparison rules out every value `==`
/// holds equal to the needle, which is read here for an enum case (itself
/// and `true`) and for a string, number or `[]` needle.
pub(crate) fn apply_in_array_haystack_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inverted: bool,
) {
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    if !(inverted ^ negated) {
        return;
    }
    let Expression::Call(Call::Function(call)) = unwrap_parens(inner) else {
        return;
    };
    let Expression::Identifier(ident) = call.function else {
        return;
    };
    if !crate::util::strip_fqn_prefix(bytes_to_str(ident.value())).eq_ignore_ascii_case("in_array")
    {
        return;
    }
    let args: Vec<&Expression<'_>> = call
        .argument_list
        .arguments
        .iter()
        .map(condition_facts::argument_value)
        .collect();
    let strict = match args.get(2).map(|arg| unwrap_parens(arg)) {
        None => false,
        Some(arg) if arg.is_true() => true,
        Some(arg) if is_false_expr(arg) => false,
        Some(_) => return,
    };
    let (Some(needle), Some(haystack)) = (args.first(), args.get(1)) else {
        return;
    };
    let Some(key) = condition_facts::expr_to_subject_key(haystack) else {
        return;
    };
    let needle = resolve_rhs_with_scope(needle, scope, ctx);
    let [needle] = needle.as_slice() else {
        return;
    };
    let removed = if let (Some((_, case)), Some(enum_class)) =
        (needle.type_string.as_enum_case(), needle.class_info.clone())
    {
        RemovedValue::EnumCase {
            enum_class,
            case: atom(case),
            loosely: !strict,
        }
    } else if strict && is_single_value(&needle.type_string) {
        RemovedValue::Identical(needle.type_string.clone())
    } else if needle.type_string.as_literal().is_some() {
        RemovedValue::LooselyEqual([needle.type_string.clone()])
    } else {
        return;
    };
    let strip = |value: &PhpType| removed.strip(value);
    seed_synthetic_key_if_needed(&key, scope, ctx);
    let types = scope.get(&key);
    if types.is_empty() {
        return;
    }
    let mut changed = false;
    let mut narrowed = Vec::with_capacity(types.len());
    for rt in types {
        match haystack_without(&rt.type_string, &strip) {
            Some(ty) if ty == rt.type_string => narrowed.push(rt.clone()),
            Some(ty) => {
                changed = true;
                narrowed.push(ResolvedType {
                    type_string: ty,
                    ..rt.clone()
                });
            }
            None => changed = true,
        }
    }
    if !changed {
        return;
    }
    if narrowed.is_empty() {
        mark_exhausted(&key, scope);
    } else {
        scope.set(&key, narrowed);
    }
}

/// The value a failed `in_array()` proves its haystack does not hold.
enum RemovedValue {
    /// One case of an enum; compared `loosely`, `true` equals it too.
    EnumCase {
        enum_class: Arc<crate::types::ClassInfo>,
        case: Atom,
        loosely: bool,
    },
    /// A value compared with `===`.
    Identical(PhpType),
    /// A literal compared with `==`.
    LooselyEqual([PhpType; 1]),
}

impl RemovedValue {
    /// `value` without what this rules out, or `None` when nothing is left.
    fn strip(&self, value: &PhpType) -> Option<PhpType> {
        match self {
            RemovedValue::EnumCase {
                enum_class,
                case,
                loosely,
            } => without_enum_case_value(value, enum_class, *case, *loosely),
            RemovedValue::Identical(excluded) => without_single_value(value, excluded),
            // An entry that could be anything stays that, as it does for
            // `===`, and as PHPStan leaves an `array<mixed>` haystack.
            RemovedValue::LooselyEqual(_) if value.is_mixed() => Some(value.clone()),
            RemovedValue::LooselyEqual(excluded) => loosely_unequal_part(value, excluded),
        }
    }
}

/// `haystack` with `strip` applied to the value of every entry it holds,
/// or `None` when an entry it must hold is left with nothing.
fn haystack_without(
    haystack: &PhpType,
    strip: &dyn Fn(&PhpType) -> Option<PhpType>,
) -> Option<PhpType> {
    if let Some(unsealed) = haystack.as_unsealed_shape() {
        let shape = haystack_without(&unsealed.shape, strip)?;
        return Some(match strip(&unsealed.value) {
            Some(value) => PhpType::unsealed_shape(shape, unsealed.key.clone(), value),
            None => shape,
        });
    }
    match haystack.kind() {
        TypeKind::Union(members) => {
            let kept: Vec<PhpType> = members
                .iter()
                .filter_map(|member| haystack_without(member, strip))
                .collect();
            (!kept.is_empty()).then(|| PhpType::union(kept))
        }
        // `in_array()` throws on anything that is not an array.
        TypeKind::Nullable(inner) => haystack_without(inner, strip),
        TypeKind::ArrayShape(entries, _) => {
            let is_list = haystack.is_list_shape();
            let mut kept = Vec::with_capacity(entries.len());
            for entry in entries.iter() {
                match strip(&entry.value_type) {
                    Some(value_type) => kept.push(crate::php_type::ShapeEntry {
                        value_type,
                        ..entry.clone()
                    }),
                    None if !entry.optional => return None,
                    // A list has no gap, so an entry that cannot be there
                    // takes the ones after it along.
                    None if is_list => break,
                    None => {}
                }
            }
            Some(if is_list {
                PhpType::list_shape(kept)
            } else {
                PhpType::array_shape(kept)
            })
        }
        _ => {
            let Some(value) = haystack
                .iterable_element_type()
                .filter(|_| haystack.is_array_like())
            else {
                return Some(haystack.clone());
            };
            match strip(&value) {
                Some(stripped) if stripped == value => Some(haystack.clone()),
                Some(stripped) => Some(with_array_value(haystack, stripped)),
                None if haystack.is_provably_non_empty() => None,
                None => Some(PhpType::array_shape(Vec::new())),
            }
        }
    }
}

/// `array` rebuilt with `value` as the type of its values.
fn with_array_value(array: &PhpType, value: PhpType) -> PhpType {
    match array.kind() {
        TypeKind::Array(_) => PhpType::array_of(value),
        TypeKind::Generic(g) if !g.args.is_empty() => {
            let mut args = g.args.clone();
            *args.last_mut().expect("checked non-empty") = value;
            PhpType::generic_atom(g.name, args)
        }
        TypeKind::Named(name) => match name.to_ascii_lowercase().as_str() {
            "list" | "non-empty-list" => PhpType::generic_atom(*name, vec![value]),
            _ => PhpType::generic_atom(*name, vec![PhpType::named(atom("array-key")), value]),
        },
        _ => array.clone(),
    }
}

/// `value` without the one value `excluded`, or `None` when nothing else
/// is left.  A `bool` without one of its two values is the other.
fn without_single_value(value: &PhpType, excluded: &PhpType) -> Option<PhpType> {
    let kept: Vec<PhpType> = value
        .union_members()
        .into_iter()
        .flat_map(|member| match member.kind() {
            TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
            _ => vec![member.clone()],
        })
        .filter_map(|member| {
            if member.is_bool() && !member.is_true() && !member.is_false() {
                if excluded.is_true() {
                    return Some(PhpType::false_());
                }
                if excluded.is_false() {
                    return Some(PhpType::true_());
                }
            }
            strip_literal_from_type(&member, excluded)
        })
        .collect();
    (!kept.is_empty()).then(|| PhpType::union(kept))
}

/// `value` without the case `case` of `enum_class`: the whole enum gives way
/// to its other cases.  Compared `loosely`, `true` equals the case as well,
/// so it goes too.
fn without_enum_case_value(
    value: &PhpType,
    enum_class: &Arc<crate::types::ClassInfo>,
    case: Atom,
    loosely: bool,
) -> Option<PhpType> {
    let enum_fqn = enum_class.fqn();
    let mut kept: Vec<PhpType> = Vec::new();
    for member in value.union_members() {
        let members = match member.kind() {
            TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
            _ => vec![member.clone()],
        };
        for member in members {
            if let Some((enum_name, member_case)) = member.as_enum_case()
                && enum_name.eq_ignore_ascii_case(&enum_fqn)
            {
                if member_case != case.as_str() {
                    kept.push(member.clone());
                }
                continue;
            }
            if let Some(name) = super::enum_cases::whole_class_name(&member)
                && name.eq_ignore_ascii_case(&enum_fqn)
            {
                kept.extend(
                    enum_class
                        .constants
                        .iter()
                        .filter(|c| c.is_enum_case && c.name != case)
                        .map(|c| PhpType::enum_case(enum_fqn, c.name)),
                );
                continue;
            }
            if loosely && member.is_true() {
                continue;
            }
            if loosely && member.is_bool() && !member.is_false() {
                kept.push(PhpType::false_());
                continue;
            }
            kept.push(member);
        }
    }
    (!kept.is_empty()).then(|| PhpType::union(kept))
}

/// Each of `values` as an enum case with its enum's class, or `None` when
/// one of them is not a case of an enum that loads.
pub(super) fn enum_case_values<'t>(
    values: impl IntoIterator<Item = &'t PhpType>,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    values
        .into_iter()
        .map(|member| {
            let (enum_name, _) = member.as_enum_case()?;
            let enum_class = (ctx.file.class_loader)(Fqn::new(enum_name))?;
            Some(ResolvedType::from_both_arc(member.clone(), enum_class))
        })
        .collect()
}

/// The needle's type once a strict `in_array` has proved it equals one of
/// the haystack's elements, or `None` when that proves nothing new.
///
/// Every alternative the needle could hold that no element could equal is
/// gone: `?string` against a `list<string>` haystack keeps only `string`,
/// which is what makes the `if (!in_array(…)) { abort(); }` gate leave a
/// definite value behind it.  Where the elements are *narrower* than the
/// alternative they match, the alternative is replaced by them, so a
/// constant list of literals narrows a `string` needle to exactly the
/// values the list names.
///
/// A needle typed `mixed`, or a haystack whose element type is unknown,
/// proves nothing worth recording — narrowing `mixed` to the element type
/// would claim the haystack is exhaustive over a type nothing constrains.
fn narrow_value_by_element(needle: &PhpType, element: &PhpType) -> Option<PhpType> {
    if needle.is_mixed() || element.is_mixed() || needle.is_untyped() || element.is_untyped() {
        return None;
    }
    let element_members = element.union_members();
    let mut kept: Vec<PhpType> = Vec::new();
    for member in needle.union_members() {
        let matching: Vec<PhpType> = element_members
            .iter()
            .filter(|e| e.is_subtype_of(member))
            .map(|e| (*e).clone())
            .collect();
        if !matching.is_empty() {
            for m in matching {
                if !kept.contains(&m) {
                    kept.push(m);
                }
            }
        } else if member.is_subtype_of(element) && !kept.contains(member) {
            kept.push(member.clone());
        }
    }
    if kept.is_empty() {
        return None;
    }
    let narrowed = PhpType::union(kept);
    (narrowed != *needle).then_some(narrowed)
}

/// The values a haystack of type `haystack` is known to hold.
///
/// A failed `in_array()` proves the needle is none of the values the
/// haystack holds, and a type that only bounds its elements names none of
/// them: a `list<string>` may hold no string at all, and a
/// `list<AdminUser>` none of the admins the needle could be.  A value is
/// named by a shape entry that is not optional and holds exactly one value
/// (`'draft'`, `null`), which is what an array literal or a constant list
/// resolves to, or by a non-empty array whose every element is that one
/// value.  A union holds only what each of its alternatives holds.
pub(super) fn values_held_by(haystack: &PhpType) -> Vec<PhpType> {
    if let Some(unsealed) = haystack.as_unsealed_shape() {
        return values_held_by(&unsealed.shape);
    }
    match haystack.kind() {
        TypeKind::ArrayShape(entries, _) => {
            let mut held: Vec<PhpType> = Vec::new();
            for entry in entries.iter() {
                if !entry.optional
                    && is_single_value(&entry.value_type)
                    && !held.contains(&entry.value_type)
                {
                    held.push(entry.value_type.clone());
                }
            }
            held
        }
        TypeKind::Union(members) => {
            let Some((first, rest)) = members.split_first() else {
                return Vec::new();
            };
            let mut held = values_held_by(first);
            for member in rest {
                if held.is_empty() {
                    break;
                }
                let other = values_held_by(member);
                held.retain(|value| other.contains(value));
            }
            held
        }
        _ => match haystack.iterable_element_type() {
            Some(element) if haystack.is_provably_non_empty() && is_single_value(&element) => {
                vec![element]
            }
            _ => Vec::new(),
        },
    }
}

/// Resolve the type of a haystack expression for `in_array` narrowing,
/// using the forward walker's scope instead of the backward scanner.
///
/// A variable whose scope type has no elements to read (a bare `array`, the
/// `[]` a list starts out as) is read from its docblock annotation instead.
pub(crate) fn resolve_in_array_haystack_type_fw(
    haystack_expr: &Expression<'_>,
    scope: &ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<PhpType> {
    // If the haystack is a simple variable, look it up in the scope.
    if let Expression::Variable(Variable::Direct(dv)) = haystack_expr {
        let var_name = bytes_to_str(dv.name).to_string();
        let joined = ResolvedType::types_joined(scope.get(&var_name));
        return joined.iterable_element_type().is_some().then_some(joined);
    }

    // For non-variable expressions (method calls, property access, etc.),
    // try resolving via the expression resolution pipeline.
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx = build_var_ctx("", ctx, &scope_resolver);
    crate::type_engine::variable::resolution::resolve_arg_raw_type(haystack_expr, &var_ctx)
}
