use super::*;
use crate::class_lookup::ResolvedClassLoader;

/// Apply what a loose comparison against a literal (`$x == 'one'`,
/// `$x != 3.5`, `$a == []`) proves about the subject, in whichever
/// direction the branch establishes.
///
/// `==` compares across types, so it pins the subject to the literal only
/// where, for the alternative in hand, it means the same as `===`: an
/// integer against an integer, a float against a float, a string against a
/// string that is not numeric (`'01' == '1'` holds, `'a' == 'b'` does not),
/// and an array against `[]`.  Every other alternative stays as it is,
/// since some of its values may compare equal.  A literal alternative is
/// kept or dropped by comparing it directly.
///
/// `true`, `false` and `null` have passes of their own.
pub(super) fn apply_loose_literal_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Expression::Binary(bin) = inner else {
        return;
    };
    let equal = match bin.operator {
        BinaryOperator::Equal(_) => !negated,
        BinaryOperator::NotEqual(_) => negated,
        _ => return,
    };
    let (subject, literal) = match (loose_comparand_type(bin.rhs), loose_comparand_type(bin.lhs)) {
        (Some(ty), _) => (bin.lhs, ty),
        (_, Some(ty)) => (bin.rhs, ty),
        _ => return,
    };
    let Some(var_name) = expr_to_subject(subject) else {
        return;
    };
    let equal = equal == truthy;
    refine_subject(&var_name, scope, ctx, |ty| {
        if equal {
            loosely_equal_part(ty, std::slice::from_ref(&literal))
        } else {
            loosely_unequal_part(ty, std::slice::from_ref(&literal))
        }
    });
}

/// Apply a non-strict `in_array($x, [...])` check whose haystack holds only
/// literals, by the same rules as `==` against each of them.
///
/// A needle that was found equals one of the elements, whichever they
/// are, while one that was not only differs from the values the haystack
/// is known to hold (see [`values_held_by`]).  The strict form is
/// [`apply_in_array_narrowing`]'s.
pub(crate) fn apply_loose_in_array_narrowing<'b>(
    condition: &'b Expression<'b>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    inverted: bool,
) {
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Some((needle, haystack)) = loose_in_array_target(inner) else {
        return;
    };
    let Some(var_name) = expr_to_subject(needle) else {
        return;
    };
    let Some(haystack) = resolve_in_array_haystack_type_fw(haystack, scope, ctx) else {
        return;
    };
    let found = !(inverted ^ negated);
    let literals: Vec<PhpType> = if found {
        let Some(element) = haystack.iterable_element_type() else {
            return;
        };
        element.union_members().into_iter().cloned().collect()
    } else {
        values_held_by(&haystack)
    };
    if !literals.is_empty() && literals.iter().all(|l| l.as_enum_case().is_some()) {
        narrow_by_loose_enum_cases(&var_name, &literals, found, scope, ctx);
        return;
    }
    if literals.is_empty() || !literals.iter().all(is_any_loose_comparand) {
        return;
    }
    let loader = ctx.file.class_loader;
    refine_subject(&var_name, scope, ctx, |ty| {
        if found {
            let parts: Vec<PhpType> = literals
                .iter()
                .filter_map(|comparand| loosely_equal_to(ty, comparand, loader))
                .collect();
            (!parts.is_empty()).then(|| PhpType::join_runtime_value_types(parts))
        } else {
            literals.iter().try_fold(ty.clone(), |kept, comparand| {
                loosely_unequal_to(&kept, comparand, loader)
            })
        }
    });
}

/// Whether [`loosely_equal_to`] can read a comparison against `ty`: a
/// literal, `[]`, `null`, a boolean or an enum case.
fn is_any_loose_comparand(ty: &PhpType) -> bool {
    is_loose_comparand(ty)
        || ty.is_null()
        || ty.is_true()
        || ty.is_false()
        || ty.as_enum_case().is_some()
}

/// The part of `ty` that can loosely equal the single value `comparand`.
fn loosely_equal_to(
    ty: &PhpType,
    comparand: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    if comparand.is_null() {
        return loosely_null_part(ty, class_loader);
    }
    if comparand.is_true() {
        return truthy_part(ty);
    }
    if comparand.is_false() {
        return condition_facts::falsy_part(ty, class_loader);
    }
    if comparand.as_enum_case().is_some() {
        let parts: Vec<PhpType> = expand_nullable(ty)
            .iter()
            .filter_map(|member| loosely_equal_enum_case(member, comparand))
            .collect();
        return (!parts.is_empty()).then(|| PhpType::join_runtime_value_types(parts));
    }
    loosely_equal_part(ty, std::slice::from_ref(comparand))
}

/// The part of `ty` that cannot loosely equal the single value `comparand`.
fn loosely_unequal_to(
    ty: &PhpType,
    comparand: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    if comparand.is_null() {
        return loosely_non_null_type(ty);
    }
    if comparand.is_true() {
        return condition_facts::falsy_part(ty, class_loader);
    }
    if comparand.is_false() {
        return truthy_part(ty);
    }
    if comparand.as_enum_case().is_some() {
        let kept: Vec<PhpType> = expand_nullable(ty)
            .into_iter()
            .filter_map(|member| match member {
                m if m == *comparand || m.is_true() => None,
                m if m.is_bool() => Some(PhpType::false_()),
                m => Some(m),
            })
            .collect();
        return (!kept.is_empty()).then(|| PhpType::union(kept));
    }
    loosely_unequal_part(ty, std::slice::from_ref(comparand))
}

/// The part of one alternative that can loosely equal the enum case `case`:
/// the case itself, and `true`, which every object equals.
fn loosely_equal_enum_case(member: &PhpType, case: &PhpType) -> Option<PhpType> {
    if member.as_enum_case().is_some() {
        return (member == case).then(|| member.clone());
    }
    if member.is_true() || member.is_bool() {
        return Some(PhpType::true_());
    }
    if member.is_mixed() {
        return Some(PhpType::union(vec![case.clone(), PhpType::true_()]));
    }
    if member.is_null()
        || member.is_false()
        || member.is_array_like()
        || member.is_int_subtype()
        || member.is_float_subtype()
        || member.is_string_subtype()
    {
        return None;
    }
    match (
        super::enum_cases::whole_class_name(member),
        case.as_enum_case(),
    ) {
        (Some(name), Some((enum_name, _)))
            if name.eq_ignore_ascii_case(enum_name) || name.eq_ignore_ascii_case("object") =>
        {
            Some(case.clone())
        }
        // Another class may be an interface the enum implements.
        _ => Some(member.clone()),
    }
}

/// The part of `ty` that is loosely equal to `null`: every falsy value but
/// `'0'`, which `null` meets as `''`.
pub(super) fn loosely_null_part(
    ty: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    let falsy = condition_facts::falsy_part(ty, class_loader)?;
    let is_zero_string = |m: &PhpType| {
        m.as_literal()
            .and_then(LiteralValue::string_content)
            .is_some_and(|text| text == "0")
    };
    if !falsy.union_members().into_iter().any(is_zero_string) {
        return Some(falsy);
    }
    let mut kept: Vec<PhpType> = falsy
        .union_members()
        .into_iter()
        .filter(|m| !is_zero_string(m))
        .cloned()
        .collect();
    match kept.len() {
        0 => None,
        1 => kept.pop(),
        _ => Some(PhpType::union(kept)),
    }
}

/// Narrow `var_name` by whether it loosely equals (`found`) one of the enum
/// cases `cases`.
///
/// An enum case compares loosely equal to itself and, like every object,
/// to `true`, and to nothing else: not to another case, not to its name or
/// backing value.  So `==` against cases rules out what `===` does, except
/// that `true` passes it.
fn narrow_by_loose_enum_cases(
    var_name: &str,
    cases: &[PhpType],
    found: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let Some(cases) = enum_case_values(cases, ctx) else {
        return;
    };
    seed_synthetic_key_if_needed(var_name, scope, ctx);
    let before = scope.get(var_name).to_vec();
    let admits_true = before.is_empty()
        || before.iter().any(|rt| {
            rt.type_string
                .union_members()
                .iter()
                .any(|m| m.is_mixed() || m.is_bool() || m.is_true())
        });
    if found {
        narrow_to_enum_cases(var_name, cases, scope, ctx);
        if admits_true {
            let mut narrowed = scope.get(var_name).to_vec();
            if same_types(&narrowed, &before) {
                narrowed.clear();
            }
            narrowed.push(ResolvedType::from_type_string(PhpType::true_()));
            scope.set(var_name, narrowed);
        }
        return;
    }
    subtract_enum_cases(var_name, &cases, scope, ctx);
    // `true` equals every case, so it was in the haystack too.
    refine_subject(var_name, scope, ctx, |ty| {
        let kept: Vec<PhpType> = expand_nullable(ty)
            .into_iter()
            .filter_map(|member| match member {
                m if m.is_true() => None,
                m if m.is_bool() => Some(PhpType::false_()),
                m => Some(m),
            })
            .collect();
        (!kept.is_empty()).then(|| PhpType::union(kept))
    });
}

/// The needle and haystack of an `in_array()` call that compares loosely:
/// two arguments, or a third that is written `false`.
fn loose_in_array_target<'b>(
    expr: &'b Expression<'b>,
) -> Option<(&'b Expression<'b>, &'b Expression<'b>)> {
    let Expression::Call(Call::Function(call)) = unwrap_parens(expr) else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    if !crate::util::strip_fqn_prefix(bytes_to_str(ident.value())).eq_ignore_ascii_case("in_array")
    {
        return None;
    }
    let args: Vec<_> = call.argument_list.arguments.iter().collect();
    match args.len() {
        2 => {}
        3 if is_false_expr(unwrap_parens(condition_facts::argument_value(args[2]))) => {}
        _ => return None,
    }
    Some((
        condition_facts::argument_value(args[0]),
        condition_facts::argument_value(args[1]),
    ))
}

/// Replace the scope's type for `var_name` with what `refine` leaves of
/// it, exhausting it when that is nothing.
fn refine_subject(
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    refine: impl Fn(&PhpType) -> Option<PhpType>,
) {
    seed_synthetic_key_if_needed(var_name, scope, ctx);
    if scope.get(var_name).is_empty() {
        return;
    }
    let null_passes = refine(&PhpType::null()).is_some();
    if !null_passes {
        scope.prove_offset(var_name);
    }
    narrow_native_bound(var_name, scope, ctx, |native| {
        native.retain_mut(|rt| match refine(&rt.type_string) {
            Some(ty) => {
                rt.type_string = ty;
                true
            }
            None => false,
        });
    });
    let types = scope.get(var_name);
    let mut changed = false;
    let mut narrowed = Vec::with_capacity(types.len());
    for rt in types {
        match refine(&rt.type_string) {
            Some(ty) if ty == rt.type_string || ty.equivalent(&rt.type_string) => {
                narrowed.push(rt.clone())
            }
            Some(ty) => {
                changed = true;
                narrowed.push(ResolvedType::from_type_string(ty));
            }
            None => changed = true,
        }
    }
    if !changed {
        return;
    }
    // Nothing left means the branch cannot run with what the subject holds.
    if narrowed.is_empty() {
        if null_passes {
            mark_exhausted_unless_missing(var_name, scope);
        } else {
            mark_exhausted(var_name, scope);
        }
    } else {
        scope.set(var_name, narrowed);
        write_offset_into_enclosing_shapes(var_name, scope, ctx);
    }
}

/// The comparand types a loose comparison is narrowed against: an int,
/// float or string literal, or the empty array.
fn loose_comparand_type(expr: &Expression<'_>) -> Option<PhpType> {
    literal_comparand_type(expr).filter(is_loose_comparand)
}

fn is_loose_comparand(ty: &PhpType) -> bool {
    ty.as_literal().is_some() || is_empty_array(ty)
}

fn is_empty_array(ty: &PhpType) -> bool {
    matches!(ty.kind(), TypeKind::ArrayShape(entries, _) if entries.is_empty())
}

/// The part of `ty` that can loosely equal one of `literals`, or `None`
/// when no part of it can.
fn loosely_equal_part(ty: &PhpType, literals: &[PhpType]) -> Option<PhpType> {
    let mut kept: Vec<PhpType> = Vec::new();
    for member in expand_nullable(ty) {
        for literal in literals {
            if let Some(part) = loosely_equal_member(&member, literal) {
                kept.push(part);
            }
        }
    }
    match kept.len() {
        0 => None,
        _ => Some(PhpType::join_runtime_value_types(kept)),
    }
}

/// The part of one non-union alternative that can loosely equal `literal`.
fn loosely_equal_member(member: &PhpType, literal: &PhpType) -> Option<PhpType> {
    // An enum case equals no scalar and no array, only itself and `true`.
    if member.as_enum_case().is_some() {
        return None;
    }
    // A comparison with a boolean casts the other side to `bool`.
    if member.is_true() || member.is_false() || member.is_bool() {
        let truthy = literal.truthiness()?;
        if member.is_true() || member.is_false() {
            return (member.is_true() == truthy).then(|| member.clone());
        }
        return Some(if truthy {
            PhpType::true_()
        } else {
            PhpType::false_()
        });
    }
    if is_empty_array(literal) {
        if member.is_array_like() {
            return (!member.is_provably_non_empty()).then(|| literal.clone());
        }
        // `null` compares with an array as `false`, and `[]` is falsy.
        if member.is_null() {
            return Some(member.clone());
        }
        if member.is_mixed() {
            return Some(PhpType::union(vec![
                literal.clone(),
                PhpType::false_(),
                PhpType::null(),
            ]));
        }
        // An array is never equal to a number or a string.
        if member.is_int_subtype() || member.is_float_subtype() || member.is_string_subtype() {
            return None;
        }
        return Some(member.clone());
    }
    let literal_value = literal.as_literal()?;
    if member.is_mixed() {
        return mixed_loosely_equal_part(literal, literal_value);
    }
    if member.is_array_like() {
        return None;
    }
    // `null` compares against a string as `''` and against a number as `0`,
    // so it only equals the literals those are.
    if member.is_null() {
        let equals_null = match literal_value {
            LiteralValue::String(_) => literal_value
                .string_content()
                .is_some_and(|text| text.is_empty()),
            LiteralValue::Int(_) => literal_value.parse_i64() == Some(0),
            LiteralValue::Float(_) => literal_value.parse_f64() == Some(0.0),
        };
        return equals_null.then(|| member.clone());
    }
    if let Some(value) = member.as_literal() {
        return match value.loosely_equals(literal_value) {
            Some(false) => None,
            _ => Some(member.clone()),
        };
    }
    // A number meets a non-numeric string as its own string form, which is
    // numeric for every int and for every float but `INF`, `-INF` and `NAN`.
    if matches!(literal_value, LiteralValue::String(_)) && !literal_value.is_numeric_string() {
        if member.is_int_subtype() {
            return None;
        }
        if member.is_float_subtype() {
            let content = literal_value.string_content().unwrap_or_default();
            return matches!(content.as_ref(), "INF" | "-INF" | "NAN").then(|| member.clone());
        }
    }
    if let Some(counterpart) = other_number_kind_part(member, literal_value) {
        return counterpart;
    }
    if !loose_means_identity(member, literal_value) {
        // A string compares with a number, or with another string, as a
        // number only when it is numeric itself (`'abc' == 1` is false), so a
        // string equal to a numeric literal is a numeric string, though not
        // necessarily that spelling of it (`' 1' == '1'`).
        let numeric_literal = match literal_value {
            LiteralValue::String(_) => literal_value.is_numeric_string(),
            LiteralValue::Int(_) | LiteralValue::Float(_) => true,
        };
        if numeric_literal && member.is_string_subtype() && member.as_literal().is_none() {
            return Some(PhpType::parse("numeric-string"));
        }
        return Some(member.clone());
    }
    literal.is_subtype_of(member).then(|| literal.clone())
}

/// The values of every type that PHP 8's `==` holds equal to `literal`, for
/// a subject that could be anything.
///
/// A number equals the ints and floats of its value and every numeric
/// string; a non-numeric string equals only itself among strings and no
/// number at all (`0 == ''` is false since PHP 8).  A bool equals the
/// literal when their truthiness agrees, and `null` equals `''` and `0`.
/// Arrays equal no scalar.  An object can: a `Stringable` one compares by
/// its string, and a number-like one (`GMP`, `BcMath\Number`) by its value.
fn mixed_loosely_equal_part(literal: &PhpType, value: &LiteralValue) -> Option<PhpType> {
    let number = match value {
        LiteralValue::Int(_) => value.parse_i64().map(|v| v as f64),
        LiteralValue::Float(_) => value.parse_f64(),
        LiteralValue::String(_) => value
            .numeric_string_value()
            .and_then(|n| n.parse_i64().map(|v| v as f64).or_else(|| n.parse_f64())),
    };
    let mut parts: Vec<PhpType> = Vec::new();
    match number {
        Some(number) => {
            if number.fract() == 0.0 && number.abs() < i64::MAX as f64 {
                parts.push(PhpType::literal_int((number as i64).to_string()));
            }
            parts.push(PhpType::literal_float(format!("{number:?}")));
            parts.push(PhpType::parse("numeric-string"));
        }
        None => {
            // A float's string form is numeric except for `INF`, `-INF` and
            // `NAN`, which a non-numeric string can spell.
            let content = value.string_content().unwrap_or_default();
            if matches!(content.as_ref(), "INF" | "-INF" | "NAN") {
                parts.push(PhpType::float());
            }
            parts.push(literal.clone());
        }
    }
    parts.push(if literal.truthiness() == Some(true) {
        PhpType::true_()
    } else {
        PhpType::false_()
    });
    if let Some(null) = loosely_equal_member(&PhpType::null(), literal) {
        parts.push(null);
    }
    parts.push(if number.is_some() {
        PhpType::object()
    } else {
        PhpType::named(atom("Stringable"))
    });
    Some(PhpType::join_runtime_value_types(parts))
}

/// The part of `ty` that cannot loosely equal any of `literals`, or `None`
/// when nothing is left.
pub(super) fn loosely_unequal_part(ty: &PhpType, literals: &[PhpType]) -> Option<PhpType> {
    let mut kept: Vec<PhpType> = Vec::new();
    for member in expand_nullable(ty) {
        let mut part = Some(member);
        for literal in literals {
            part = part.and_then(|m| loosely_unequal_member(&m, literal));
        }
        kept.extend(part);
    }
    match kept.len() {
        0 => None,
        1 => kept.pop(),
        _ => Some(PhpType::union(kept)),
    }
}

/// The part of one non-union alternative that cannot loosely equal
/// `literal`.  Ruling out one value of a type that holds others leaves
/// the type, except that an array unequal to `[]` has entries.
fn loosely_unequal_member(member: &PhpType, literal: &PhpType) -> Option<PhpType> {
    // A comparison with a boolean casts the other side to `bool`.
    if member.is_true() || member.is_false() || member.is_bool() {
        let Some(truthy) = literal.truthiness() else {
            return Some(member.clone());
        };
        if member.is_true() || member.is_false() {
            return (member.is_true() != truthy).then(|| member.clone());
        }
        return Some(if truthy {
            PhpType::false_()
        } else {
            PhpType::true_()
        });
    }
    // `null` equals every value it compares with as `''`, `0` or `false`.
    if member.is_null() {
        return loosely_equal_member(member, literal)
            .is_none()
            .then(|| member.clone());
    }
    if member.is_mixed() {
        return member.mixed_without(&loosely_equal_values(literal));
    }
    if is_empty_array(literal) {
        if !member.is_array_like() {
            return Some(member.clone());
        }
        if is_empty_array(member) {
            return None;
        }
        return Some(member.non_empty_array_form());
    }
    let literal_value = literal.as_literal()?;
    match member.as_literal() {
        Some(value) if value.loosely_equals(literal_value) == Some(true) => None,
        Some(_) => Some(member.clone()),
        // Where `==` means `===`, ruling the literal out is what `!==`
        // does: an `int` unequal to `0` is `int<min, -1>|int<1, max>`, and
        // a `string` unequal to `''` is a `non-empty-string`.
        None if loose_means_identity(member, literal_value) => {
            if literal_value
                .string_content()
                .is_some_and(|text| text.is_empty())
            {
                refine_non_empty_type(member, EmptyValue::String)
            } else {
                strip_literal_from_type(member, literal)
            }
        }
        None => Some(member.clone()),
    }
}

/// The values of a closed set that PHP 8's `==` certainly holds equal to
/// `literal`, which a failed comparison rules out of a `mixed`: the literal,
/// the same number as the other number kind and as its integer string, the
/// boolean of its truthiness, and `null` where that equals it.
///
/// `[]` is equal to `false` and `null` and to no other value but itself.
fn loosely_equal_values(literal: &PhpType) -> PhpType {
    let mut parts: Vec<PhpType> = vec![literal.clone()];
    if let Some(value) = literal.as_literal() {
        let number = match value {
            LiteralValue::Int(_) => value.parse_i64().map(|v| v as f64),
            LiteralValue::Float(_) => value.parse_f64(),
            LiteralValue::String(_) => value
                .numeric_string_value()
                .and_then(|n| n.parse_i64().map(|v| v as f64).or_else(|| n.parse_f64())),
        };
        if let Some(number) = number {
            if number.fract() == 0.0 && number.abs() < i64::MAX as f64 {
                let int = (number as i64).to_string();
                parts.push(PhpType::literal_int(int.clone()));
                parts.push(PhpType::literal_string_value(int));
            }
            parts.push(PhpType::literal_float(format!("{number:?}")));
        }
    }
    parts.push(if literal.truthiness() == Some(true) {
        PhpType::true_()
    } else {
        PhpType::false_()
    });
    if is_empty_array(literal) || loosely_equal_member(&PhpType::null(), literal).is_some() {
        parts.push(PhpType::null());
    }
    let mut unique: Vec<PhpType> = Vec::with_capacity(parts.len());
    for part in parts {
        if !unique.iter().any(|known| known.equivalent(&part)) {
            unique.push(part);
        }
    }
    PhpType::join_runtime_value_types(unique)
}

/// The part of `member` that loosely equals `literal`, a number of the
/// other kind: an int and a float compare by value, so a `float` equals
/// `0` only as `0.0`, and an `int` equals `3.0` only as `3` and `3.5` not
/// at all.  The outer `None` means the rule does not apply: `member` and
/// `literal` are not an int and a float, or the value is too large for a
/// float to hold exactly.
fn other_number_kind_part(member: &PhpType, literal: &LiteralValue) -> Option<Option<PhpType>> {
    // Every integer up to 2^53 has an exact float.
    const EXACT: f64 = 9_007_199_254_740_992.0;
    match literal {
        LiteralValue::Int(_) if member.is_float() => {
            let value = literal.parse_i64()? as f64;
            (value.abs() <= EXACT).then(|| Some(PhpType::literal_float(format!("{value:?}"))))
        }
        LiteralValue::Float(_) if member.is_int_subtype() => {
            let value = literal.parse_f64()?;
            if value.fract() != 0.0 {
                return Some(None);
            }
            if value.abs() > EXACT {
                return None;
            }
            let int = PhpType::literal_int((value as i64).to_string());
            Some(int.is_subtype_of(member).then_some(int))
        }
        _ => None,
    }
}

/// Whether `==` against `literal` holds for a value of `member` exactly
/// when `===` does.
fn loose_means_identity(member: &PhpType, literal: &LiteralValue) -> bool {
    match literal {
        LiteralValue::Int(_) => member.is_int_subtype(),
        LiteralValue::Float(_) => member.is_float(),
        LiteralValue::String(_) => !literal.is_numeric_string() && member.is_string_subtype(),
    }
}

/// The alternatives of `ty`, with a nullable wrapper split into its inner
/// type and `null`.
fn expand_nullable(ty: &PhpType) -> Vec<PhpType> {
    let mut out = Vec::new();
    for member in ty.union_members() {
        match member.kind() {
            TypeKind::Nullable(inner) => {
                out.extend(inner.union_members().into_iter().cloned());
                out.push(PhpType::null());
            }
            _ => out.push(member.clone()),
        }
    }
    out
}

/// The part of `ty` that is not loosely equal to `null`, or `None` when
/// every value it holds is.
pub(super) fn loosely_non_null_type(ty: &PhpType) -> Option<PhpType> {
    let mut kept: Vec<PhpType> = Vec::new();
    for member in ty.union_members() {
        let members = match member.kind() {
            TypeKind::Nullable(inner) => vec![inner.clone(), PhpType::null()],
            _ => vec![member.clone()],
        };
        for member in members {
            if member.is_null() || member.is_false() {
                continue;
            }
            if member.is_bool() && !member.is_true() {
                kept.push(PhpType::true_());
                continue;
            }
            if member.is_array_like() {
                kept.extend(refine_non_empty_type(&member, EmptyValue::Array));
                continue;
            }
            if member.as_literal().is_some() {
                if member.truthiness() == Some(false)
                    && !member
                        .as_literal()
                        .and_then(LiteralValue::string_content)
                        .is_some_and(|text| text == "0")
                {
                    continue;
                }
                kept.push(member);
                continue;
            }
            if member.is_int_subtype() {
                kept.extend(strip_literal_from_type(&member, &PhpType::literal_int("0")));
                continue;
            }
            if member.is_string_subtype() {
                kept.extend(refine_non_empty_type(&member, EmptyValue::String));
                continue;
            }
            kept.push(member);
        }
    }
    match kept.len() {
        0 => None,
        1 => kept.pop(),
        _ => Some(PhpType::union(kept)),
    }
}
