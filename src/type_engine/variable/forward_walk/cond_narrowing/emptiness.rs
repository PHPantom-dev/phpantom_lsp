use super::*;

use crate::type_engine::type_ops::int_interval::IntInterval;

/// Extract the subject of a `count()`/`sizeof()` or `strlen()` comparison
/// against an integer literal, which empty value the call measures, and
/// whether the condition holds exactly when the subject is not that value.
///
/// `count($x) > 0`, `count($x) !== 0` and `count($x) >= 1` all prove the
/// subject is non-empty; `count($x) === 0` and `count($x) < 1` prove the
/// opposite, which is what the inverse branch of the same `if` (or the
/// fall-through of `if (count($x) === 0) { throw; }`) reads. A bound that
/// neither proves — `count($x) < 5` says nothing, and `count($x) > -1` is
/// vacuous — yields `None`.  A length says the same of a string: zero is
/// `''`, anything more is a `non-empty-string`.
///
/// The last flag says whether the *other* branch proves the opposite.
/// `count($x) > 1` proves the subject non-empty where it holds, but
/// falling through it leaves one entry exactly as possible as none, so
/// nothing may be concluded there.
///
/// The literal may be written on either side, and a leading `!` flips the
/// answer.
pub(super) fn extract_count_emptiness_check(
    expr: &Expression<'_>,
) -> Option<(String, EmptyValue, bool, bool)> {
    let (inner, negated) = condition_facts::unwrap_condition_negation(expr);
    let Expression::Binary(bin) = inner else {
        return None;
    };
    if let Some((subject, non_empty)) = array_key_end_null_check(bin) {
        return Some((subject, EmptyValue::Array, non_empty != negated, true));
    }

    // `count($x) OP n`, or `n OP count($x)` with the comparison flipped so
    // the subject is always on the left.
    let ((subject, empty), comparison, bound) =
        match (count_call_subject(bin.lhs), count_call_subject(bin.rhs)) {
            (Some(subject), _) => (
                subject,
                Comparison::of(&bin.operator)?,
                count_bound(bin.rhs)?,
            ),
            (_, Some(subject)) => (
                subject,
                Comparison::of(&bin.operator)?.flipped(),
                count_bound(bin.lhs)?,
            ),
            _ => return None,
        };

    // Neither call returns a negative number, so a bound below zero
    // makes the comparison say nothing about the subject either way.
    let non_empty = match comparison {
        Comparison::Greater if bound >= 0 => true,
        Comparison::GreaterOrEqual if bound >= 1 => true,
        Comparison::NotEqual if bound == 0 => true,
        Comparison::Equal if bound == 0 => false,
        Comparison::Less if bound == 1 => false,
        Comparison::LessOrEqual if bound == 0 => false,
        _ => return None,
    };

    // The comparison splits emptiness in two only when its boundary sits
    // at "has at least one entry".  Every arm that proves emptiness does;
    // of the ones that prove the opposite, only the three that mean
    // `count($x) >= 1` do.
    let complement_exact = !non_empty
        || matches!(
            (comparison, bound),
            (Comparison::Greater, 0) | (Comparison::GreaterOrEqual, 1) | (Comparison::NotEqual, 0)
        );

    Some((subject, empty, non_empty != negated, complement_exact))
}

/// The comparison a `count()` check is written with, reduced to the six
/// orderings so the subject can be moved to the left of it.
#[derive(Clone, Copy)]
enum Comparison {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
}

impl Comparison {
    fn of(operator: &BinaryOperator<'_>) -> Option<Comparison> {
        Some(match operator {
            BinaryOperator::LessThan(_) => Comparison::Less,
            BinaryOperator::LessThanOrEqual(_) => Comparison::LessOrEqual,
            BinaryOperator::GreaterThan(_) => Comparison::Greater,
            BinaryOperator::GreaterThanOrEqual(_) => Comparison::GreaterOrEqual,
            BinaryOperator::Equal(_) | BinaryOperator::Identical(_) => Comparison::Equal,
            BinaryOperator::NotEqual(_) | BinaryOperator::NotIdentical(_) => Comparison::NotEqual,
            _ => return None,
        })
    }

    /// Whether the comparison holds for operands that order this way.
    fn admits(self, ordering: std::cmp::Ordering) -> bool {
        use std::cmp::Ordering;
        match self {
            Comparison::Less => ordering == Ordering::Less,
            Comparison::LessOrEqual => ordering != Ordering::Greater,
            Comparison::Greater => ordering == Ordering::Greater,
            Comparison::GreaterOrEqual => ordering != Ordering::Less,
            Comparison::Equal => ordering == Ordering::Equal,
            Comparison::NotEqual => ordering != Ordering::Equal,
        }
    }

    /// The comparison that holds when its two operands swap places.
    fn flipped(self) -> Comparison {
        match self {
            Comparison::Less => Comparison::Greater,
            Comparison::LessOrEqual => Comparison::GreaterOrEqual,
            Comparison::Greater => Comparison::Less,
            Comparison::GreaterOrEqual => Comparison::LessOrEqual,
            Comparison::Equal => Comparison::Equal,
            Comparison::NotEqual => Comparison::NotEqual,
        }
    }
}

/// The subject of a `count($x)`/`sizeof($x)` or `strlen($x)`/
/// `mb_strlen($x)` call, as a narrowing key, with the empty value the call
/// returns zero for.
pub(super) fn count_call_subject(expr: &Expression<'_>) -> Option<(String, EmptyValue)> {
    let Expression::Call(Call::Function(call)) = unwrap_parens(expr) else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    let name = crate::ci_map::fold(crate::util::strip_fqn_prefix(bytes_to_str(ident.value())));
    let empty = match name.as_ref() {
        "count" | "sizeof" => EmptyValue::Array,
        "strlen" | "mb_strlen" => EmptyValue::String,
        _ => return None,
    };
    // `count($x, COUNT_RECURSIVE)` still counts the top level's entries,
    // and `mb_strlen($x, $encoding)` is zero only for `''` whatever the
    // encoding, so a second argument does not change what a zero/non-zero
    // result proves about the subject.
    let first = call.argument_list.arguments.first()?;
    let arg = match first {
        Argument::Positional(pos) => pos.value,
        Argument::Named(named) => named.value,
    };
    Some((expr_to_subject(arg)?, empty))
}

/// `array_key_first($x) !== null` (or `array_key_last()`, either operand
/// order, also through an assignment of the call): the subject and whether
/// the comparison holding proves it non-empty.  The key is `null` only for
/// an empty array.  A loose `== null` also matches the key `0`, so it says
/// nothing.
fn array_key_end_null_check(bin: &Binary<'_>) -> Option<(String, bool)> {
    let non_empty = match bin.operator {
        BinaryOperator::NotIdentical(_) => true,
        BinaryOperator::Identical(_) => false,
        _ => return None,
    };
    let is_null =
        |e: &Expression<'_>| matches!(unwrap_parens(e), Expression::Literal(Literal::Null(_)));
    let call = if is_null(bin.rhs) {
        bin.lhs
    } else if is_null(bin.lhs) {
        bin.rhs
    } else {
        return None;
    };
    let call = match unwrap_parens(call) {
        Expression::Assignment(assignment)
            if matches!(assignment.operator, AssignmentOperator::Assign(_)) =>
        {
            assignment.rhs
        }
        other => other,
    };
    let Expression::Call(Call::Function(call)) = unwrap_parens(call) else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    let name = crate::ci_map::fold(crate::util::strip_fqn_prefix(bytes_to_str(ident.value())));
    if !matches!(name.as_ref(), "array_key_first" | "array_key_last") {
        return None;
    }
    let arg = match call.argument_list.arguments.first()? {
        Argument::Positional(pos) => pos.value,
        Argument::Named(named) => named.value,
    };
    Some((expr_to_subject(arg)?, non_empty))
}

/// The bound a `count()` comparison is written against: a plain decimal
/// integer literal, optionally negated. A hexadecimal, octal, or
/// separator-laden literal is not worth decoding for the handful of bounds
/// this reads.
fn count_bound(expr: &Expression<'_>) -> Option<i64> {
    match unwrap_parens(expr) {
        Expression::Literal(Literal::Integer(lit)) => bytes_to_str(lit.raw).parse().ok(),
        Expression::UnaryPrefix(prefix)
            if matches!(prefix.operator, UnaryPrefixOperator::Negation(_)) =>
        {
            count_bound(prefix.operand).map(|value| -value)
        }
        _ => None,
    }
}

/// Apply what a strict comparison against a literal proves about the
/// subject, in whichever direction the branch establishes.
///
/// The equal branch pins the subject to the literal when the type it
/// carries has room for it, and exhausts it when no alternative could
/// hold it ([`cannot_be_identical_to`]). The unequal branch drops every
/// alternative the literal covers, which is what lets a discriminant
/// (`if ($this->state === 'notLoaded') { … }`) leave its sentinel behind
/// in the branch that ruled it out, and exhausts a subject that held
/// nothing else.
pub(super) fn apply_literal_identity_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let Some((var_name, literal, equal)) = extract_literal_identity_check(condition) else {
        return;
    };
    let equal = equal == truthy;
    seed_synthetic_key_if_needed(&var_name, scope, ctx);
    let types = scope.get(&var_name).to_vec();

    if equal {
        let admits = |ty: &PhpType| {
            ty.union_members()
                .iter()
                .any(|member| literal.is_subtype_of(member))
        };
        // An unknown subject (an offset on a receiver whose class does not
        // exist) admits every value, so the identity alone decides it.
        if types.is_empty() {
            scope.set(&var_name, vec![ResolvedType::from_type_string(literal)]);
            write_offset_into_enclosing_shapes(&var_name, scope, ctx);
        } else if types.iter().any(|rt| admits(&rt.type_string)) {
            narrow_to_in_scope(&var_name, scope, literal.clone(), admits);
            scope.prove_offset(&var_name);
            write_offset_into_enclosing_shapes(&var_name, scope, ctx);
        } else if types
            .iter()
            .all(|rt| cannot_be_identical_to(&rt.type_string, &literal))
        {
            mark_exhausted(&var_name, scope);
        }
        return;
    }
    if types.is_empty() {
        return;
    }

    let kept: Vec<ResolvedType> = types
        .into_iter()
        .filter_map(|mut rt| {
            let without_class =
                strip_final_class_name_from_type(&rt.type_string, &literal, ctx.file.class_loader)?;
            rt.type_string = strip_literal_from_type(&without_class, &literal)?;
            Some(rt)
        })
        .collect();
    if kept.is_empty() {
        mark_exhausted_unless_missing(&var_name, scope);
    } else {
        scope.set_narrowed(&var_name, kept);
        write_offset_into_enclosing_shapes(&var_name, scope, ctx);
    }
}

/// What a strict comparison of `var_name` against a literal proves about
/// a value of type `ty`, where `holds` says which way the comparison came
/// out: the type rather than a scope edit, for a condition read outside
/// the walk (a filter callback's body).
///
/// The rules are [`apply_literal_identity_narrowing`]'s, plus the empty
/// value refinement that makes `$s !== ''` a `non-empty-string`. Returns
/// `None` when the condition is no such comparison of `var_name` or proves
/// nothing about it, and the empty sentinel when no value of `ty` passes.
pub(crate) fn narrow_type_by_literal_identity(
    condition: &Expression<'_>,
    var_name: &str,
    ty: &PhpType,
    holds: bool,
    class_loader: Option<&crate::class_lookup::ResolvedClassLoader<'_>>,
) -> Option<PhpType> {
    if let Some((name, empty, non_empty)) = extract_empty_value_check(condition)
        && name == var_name
    {
        let refined = if non_empty == holds {
            refine_non_empty_type(ty, empty)
        } else {
            refine_empty_type(ty, empty)
        };
        return Some(refined.unwrap_or_else(PhpType::empty_sentinel));
    }
    let (name, literal, equal) = extract_literal_identity_check(condition)?;
    if name != var_name {
        return None;
    }
    if equal == holds {
        if ty
            .union_members()
            .iter()
            .any(|member| literal.is_subtype_of(member))
        {
            return Some(literal);
        }
        return cannot_be_identical_to(ty, &literal).then(PhpType::empty_sentinel);
    }
    let without_class = match class_loader {
        Some(loader) => strip_final_class_name_from_type(ty, &literal, loader),
        None => Some(ty.clone()),
    };
    Some(
        without_class
            .and_then(|ty| strip_literal_from_type(&ty, &literal))
            .unwrap_or_else(PhpType::empty_sentinel),
    )
}

/// Whether no value `ty` describes is identical to the int, float or
/// string literal `literal`.
///
/// Only types whose values the subtype check knows exactly answer `true`:
/// literals, integer ranges, the scalar keywords, and arrays, which no
/// scalar is identical to. A class-string, a template, an unknown class or
/// anything composite may hold the literal for all this can tell, so a
/// comparison against it is left to describe a branch that can run.
pub(super) fn cannot_be_identical_to(ty: &PhpType, literal: &PhpType) -> bool {
    let Some(value) = literal.as_literal() else {
        return false;
    };
    if !matches!(
        value,
        LiteralValue::Int(_) | LiteralValue::Float(_) | LiteralValue::String(_)
    ) {
        return false;
    }
    match ty.kind() {
        TypeKind::Union(members) => members
            .iter()
            .all(|member| cannot_be_identical_to(member, literal)),
        TypeKind::Nullable(inner) => cannot_be_identical_to(inner, literal),
        TypeKind::Literal(_) | TypeKind::IntRange(..) => !literal.is_subtype_of(ty),
        TypeKind::Array(_) | TypeKind::ArrayShape(..) => true,
        TypeKind::Generic(generic) => {
            ty.is_array_like() && !generic.name.eq_ignore_ascii_case("iterable")
        }
        TypeKind::Named(name) => {
            let known = ty.is_null()
                || ty.is_bool()
                || ty.is_true()
                || ty.is_false()
                || ty.is_int_subtype()
                || ty.is_float_subtype()
                || (ty.is_string_subtype() && !name.contains("class-string"))
                || (ty.is_array_like() && !name.eq_ignore_ascii_case("iterable"));
            known && !literal.is_subtype_of(ty)
        }
        _ => false,
    }
}

/// Rebuild a union from what a per-member refinement leaves of it.
///
/// Every refinement below distributes over a union this way: `None` when
/// no member survives, the member itself when exactly one does. Each one
/// therefore calls this on its way in and then only has to answer for a
/// single type. A union `original` tagged benevolent stays benevolent:
/// ruling a value out does not make what is left any less lenient.
fn refine_union_members(
    original: &PhpType,
    members: &[PhpType],
    refine: impl Fn(&PhpType) -> Option<PhpType>,
) -> Option<PhpType> {
    let refined: Vec<PhpType> = members.iter().filter_map(refine).collect();
    match refined.len() {
        0 => None,
        1 => refined.into_iter().next(),
        _ => Some(PhpType::union(refined).with_benevolence_of(original)),
    }
}

/// Remove every alternative of `ty` that the literal `excluded` covers,
/// returning `None` when that leaves nothing.
///
/// Only alternatives the literal fully accounts for go: `'notLoaded'`
/// drops out of `bool|'notLoaded'|null`, while a bare `string` stays put
/// in `string|null` — ruling out one of its values does not rule out the
/// type.
pub(super) fn strip_literal_from_type(ty: &PhpType, excluded: &PhpType) -> Option<PhpType> {
    if let TypeKind::Union(members) = ty.kind() {
        return refine_union_members(ty, members, |member| {
            strip_literal_from_type(member, excluded)
        });
    }
    if let TypeKind::Nullable(inner) = ty.kind() {
        if excluded.is_null() {
            return Some(inner.clone());
        }
        let kept = strip_literal_from_type(inner, excluded)?;
        return Some(PhpType::nullable(kept));
    }
    if let Some(kept) = strip_array_literal_from_shape(ty, excluded) {
        return kept;
    }
    if let Some(kept) = strip_int_literal_from_range_edge(ty, excluded) {
        return kept;
    }
    if ty.is_bool() && (excluded.is_true() || excluded.is_false()) {
        return Some(if excluded.is_true() {
            PhpType::false_()
        } else {
            PhpType::true_()
        });
    }
    // Ruling out `''` leaves the non-empty counterpart of a string type,
    // as `$x !== ''` does.
    if ty.is_subtype_of(&PhpType::string())
        && excluded
            .as_literal()
            .and_then(LiteralValue::string_content)
            .as_deref()
            == Some("")
    {
        return refine_non_empty_type(ty, EmptyValue::String);
    }
    (!ty.is_subtype_of(excluded)).then(|| ty.clone())
}

/// Remove the class `excluded` names from every `class-string<…>` in `ty`
/// when that class is final, returning `None` when that leaves nothing.
///
/// A `class-string<Foo>` of a final `Foo` holds the one name `'Foo'`, so
/// `$class !== Foo::class` rules it out, the way it rules out the literal
/// itself.  A class that can be extended stays: its class-string also
/// holds the names of its subclasses.
pub(super) fn strip_final_class_name_from_type(
    ty: &PhpType,
    excluded: &PhpType,
    class_loader: &crate::class_lookup::ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    let Some(name) = excluded.as_literal().and_then(LiteralValue::string_content) else {
        return Some(ty.clone());
    };
    let name = name.trim_start_matches('\\');
    let is_excluded_final = |member: &PhpType| {
        let TypeKind::Named(class) = member.kind() else {
            return false;
        };
        class.trim_start_matches('\\').eq_ignore_ascii_case(name)
            && class_loader(crate::class_lookup::Fqn::new(class)).is_some_and(|cls| {
                cls.is_final_for_types() || cls.kind == crate::types::ClassLikeKind::Enum
            })
    };
    if let TypeKind::Union(members) = ty.kind() {
        return refine_union_members(ty, members, |member| {
            strip_final_class_name_from_type(member, excluded, class_loader)
        });
    }
    let member = ty;
    {
        if let TypeKind::Nullable(inner) = member.kind() {
            return strip_final_class_name_from_type(inner, excluded, class_loader)
                .map(PhpType::nullable);
        }
        let Some(inner) = member.unwrap_class_string_inner() else {
            return Some(member.clone());
        };
        let classes = inner.union_members();
        if !classes.iter().any(|c| is_excluded_final(c)) {
            return Some(member.clone());
        }
        let kept: Vec<PhpType> = classes
            .into_iter()
            .filter(|c| !is_excluded_final(c))
            .cloned()
            .collect();
        match kept.len() {
            0 => None,
            1 => Some(PhpType::class_string(kept.into_iter().next())),
            _ => Some(PhpType::class_string(Some(PhpType::union(kept)))),
        }
    }
}

/// Rule the integer literal `excluded` out of the range `ty` (`int`,
/// `int<a, b>` or one of the named refinements like `non-negative-int`):
/// by moving the edge it sits on, so `int<0, max>` without `0` is
/// `int<1, max>`, which is what `if (0 === $id) { throw; }` leaves behind,
/// or by splitting the range around it.
///
/// The outer `None` means the rule does not apply: `excluded` is not an
/// integer literal, `ty` is not an integer range, or the value is outside
/// it. The inner `None` means nothing is left.
fn strip_int_literal_from_range_edge(ty: &PhpType, excluded: &PhpType) -> Option<Option<PhpType>> {
    let TypeKind::Literal(literal) = excluded.kind() else {
        return None;
    };
    if !matches!(**literal, LiteralValue::Int(_)) || matches!(ty.kind(), TypeKind::Literal(_)) {
        return None;
    }
    let value = literal.parse_i64()?;
    let interval = IntInterval::of_int(ty)?;
    if let Some(kept) = interval.without_edge(value) {
        return Some(kept.map(IntInterval::into_type));
    }
    // A value strictly inside the range splits it in two: `int` without `0`
    // is `int<min, -1>|int<1, max>`.
    let inside =
        interval.min.is_none_or(|min| min < value) && interval.max.is_none_or(|max| max > value);
    if !inside {
        return None;
    }
    // `PHP_INT_MIN` and `PHP_INT_MAX` sit on an unbounded edge, so there is
    // nothing on their far side.
    let below = value.checked_sub(1).map(|max| IntInterval {
        min: interval.min,
        max: Some(max),
    });
    let above = value.checked_add(1).map(|min| IntInterval {
        min: Some(min),
        max: interval.max,
    });
    Some(Some(PhpType::union(
        below
            .into_iter()
            .chain(above)
            .map(IntInterval::into_type)
            .collect(),
    )))
}

/// Rule the array literal `excluded` out of the sealed shape `ty`.
///
/// A shape holds every combination of the values its entries allow, and
/// taking one combination away leaves a shape only when the others agree
/// with it in every entry but one: that entry then loses the literal's
/// value, which is what `$arr !== [null]` proves about an `array{?string}`.
/// When two entries can each differ from the literal, what is left is no
/// longer one shape (`array{int, ?string}` minus `[1, null]` still holds
/// `[2, null]`), so the shape is kept whole.
///
/// The outer `None` means the rule does not apply: either side is not a
/// sealed shape, `ty` has an optional entry, `excluded` is not one value, or
/// the keys differ (`===` compares their order too). The inner `None` means
/// nothing is left.
fn strip_array_literal_from_shape(ty: &PhpType, excluded: &PhpType) -> Option<Option<PhpType>> {
    let (TypeKind::ArrayShape(entries, _), TypeKind::ArrayShape(literal, _)) =
        (ty.kind(), excluded.kind())
    else {
        return None;
    };
    if entries.iter().any(|entry| entry.optional) || !is_single_value(excluded) {
        return None;
    }
    if crate::php_type::runtime_shape_keys(entries)?
        != crate::php_type::runtime_shape_keys(literal)?
    {
        return None;
    }
    let mut differing = entries
        .iter()
        .zip(literal.iter())
        .enumerate()
        .filter(|(_, (entry, value))| !entry.value_type.is_subtype_of(&value.value_type));
    let Some((index, (entry, value))) = differing.next() else {
        // Every entry already holds the literal's value.
        return Some(None);
    };
    if differing.next().is_some() {
        return Some(Some(ty.clone()));
    }
    let Some(kept) = strip_literal_from_type(&entry.value_type, &value.value_type) else {
        return Some(None);
    };
    let mut narrowed = entries.to_vec();
    narrowed[index].value_type = kept;
    let shape = PhpType::array_shape(narrowed);
    Some(Some(if ty.is_list_shape() {
        PhpType::as_list_shape(shape)
    } else {
        shape
    }))
}

/// Whether `ty` holds exactly one value: a scalar literal, `null`, `true`,
/// `false`, an enum case, or a sealed shape whose every entry is one of
/// those.
pub(super) fn is_single_value(ty: &PhpType) -> bool {
    if ty.as_enum_case().is_some() {
        return true;
    }
    match ty.kind() {
        TypeKind::Literal(_) => true,
        TypeKind::Named(name) => ["null", "true", "false"]
            .iter()
            .any(|keyword| name.eq_ignore_ascii_case(keyword)),
        TypeKind::ArrayShape(entries, _) => entries
            .iter()
            .all(|entry| !entry.optional && is_single_value(&entry.value_type)),
        _ => false,
    }
}

/// Narrow a subject whose alternatives include number literals by an
/// ordering comparison against a written-out number.
///
/// `0.0|1.0` is `1.0` inside `if ($x > 0)` and `0.0` past it: each literal
/// either passes the comparison or does not.  Alternatives that are not
/// number literals stay, since a comparison rules out only some of the
/// values a `float` or an `int` can hold.
/// Narrow the integer `subject` ordered against `other`, an operand that is
/// not a written number, by the integer range `other` resolves to.
///
/// Where `subject < other` held, `subject` is below the largest value
/// `other` can have; where it failed, `subject` is at least the smallest.
/// An operand that is not an integer, or not bounded on the side that
/// matters, proves nothing.
fn apply_computed_order_narrowing(
    subject: &Expression<'_>,
    other: &Expression<'_>,
    comparison: Comparison,
    holds: bool,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) {
    let (subject, step) = stepped_subject(subject);
    let Some(var_name) = expr_to_subject(subject) else {
        return;
    };
    let (less, or_equal) = match (comparison, holds) {
        (Comparison::Less, true) | (Comparison::GreaterOrEqual, false) => (true, false),
        (Comparison::LessOrEqual, true) | (Comparison::Greater, false) => (true, true),
        (Comparison::Greater, true) | (Comparison::LessOrEqual, false) => (false, false),
        (Comparison::GreaterOrEqual, true) | (Comparison::Less, false) => (false, true),
        _ => return,
    };
    let scope_resolver = scope.snapshot_resolver();
    let var_ctx = build_var_ctx("", ctx, &scope_resolver);
    let Some(other_type) =
        crate::type_engine::variable::resolution::resolve_arg_raw_type(other, &var_ctx)
    else {
        return;
    };
    if !other_type
        .union_members()
        .iter()
        .all(|member| member.is_int_subtype())
    {
        return;
    }
    let Some(interval) = IntInterval::of_operand(&other_type) else {
        return;
    };
    let Some(bound) = (if less { interval.max } else { interval.min }) else {
        return;
    };
    let Some(bound) = step_bound(bound, step, &var_name, scope, ctx) else {
        return;
    };
    let Some(admitted) = IntInterval::ordered_against(bound, less, or_equal) else {
        return;
    };
    let bound = LiteralValue::Int(bound.to_string().into());
    let keep = |member: &LiteralValue| {
        let Some(ordering) = compare_numbers(member, &bound) else {
            return true;
        };
        match (less, or_equal) {
            (true, false) => ordering == std::cmp::Ordering::Less,
            (true, true) => ordering != std::cmp::Ordering::Greater,
            (false, false) => ordering == std::cmp::Ordering::Greater,
            (false, true) => ordering != std::cmp::Ordering::Less,
        }
    };
    seed_synthetic_key_if_needed(&var_name, scope, ctx);
    if scope.get(&var_name).is_empty() {
        return;
    }
    retain_literals_in_scope(&var_name, scope, &keep, Some(admitted), ctx);
}

pub(super) fn apply_literal_order_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Expression::Binary(bin) = inner else {
        return;
    };
    let Some(comparison) = Comparison::of(&bin.operator) else {
        return;
    };
    if matches!(comparison, Comparison::Equal | Comparison::NotEqual) {
        return;
    }
    let number_literal = |expr: &Expression<'_>| {
        literal_comparand_type(expr).filter(|ty| {
            matches!(
                ty.as_literal(),
                Some(LiteralValue::Int(_) | LiteralValue::Float(_))
            )
        })
    };
    let (subject, comparison, bound) = match (number_literal(bin.rhs), number_literal(bin.lhs)) {
        (Some(bound), _) => (bin.lhs, comparison, bound),
        (_, Some(bound)) => (bin.rhs, comparison.flipped(), bound),
        _ => {
            // A bound the code computes counts as much as one it writes:
            // `$i < count([])` holds for no `$i` at all.
            let holds = truthy != negated;
            for (subject, other, comparison) in [
                (bin.lhs, bin.rhs, comparison),
                (bin.rhs, bin.lhs, comparison.flipped()),
            ] {
                apply_computed_order_narrowing(subject, other, comparison, holds, scope, ctx);
            }
            return;
        }
    };
    let (subject, step) = stepped_subject(subject);
    let Some(var_name) = expr_to_subject(subject) else {
        return;
    };
    let Some(bound) = bound.as_literal() else {
        return;
    };
    let stepped;
    let bound = if step == 0 {
        bound
    } else {
        let Some(shifted) = bound
            .parse_i64()
            .filter(|_| matches!(bound, LiteralValue::Int(_)))
            .and_then(|bound| step_bound(bound, step, &var_name, scope, ctx))
        else {
            return;
        };
        stepped = LiteralValue::Int(shifted.to_string().into());
        &stepped
    };
    let holds = truthy != negated;
    let keep = |member: &LiteralValue| {
        let Some(ordering) = compare_numbers(member, bound) else {
            return true;
        };
        comparison.admits(ordering) == holds
    };
    // An integer bound also cuts the integer types down to the side of it
    // the branch sees: `int` is `int<1, max>` inside `if ($x > 0)`.
    let admitted = match bound {
        LiteralValue::Int(_) => bound.parse_i64().and_then(|bound| {
            let (less, or_equal) = match (comparison, holds) {
                (Comparison::Less, true) | (Comparison::GreaterOrEqual, false) => (true, false),
                (Comparison::LessOrEqual, true) | (Comparison::Greater, false) => (true, true),
                (Comparison::Greater, true) | (Comparison::LessOrEqual, false) => (false, false),
                (Comparison::GreaterOrEqual, true) | (Comparison::Less, false) => (false, true),
                _ => return None,
            };
            IntInterval::ordered_against(bound, less, or_equal)
        }),
        _ => None,
    };
    seed_synthetic_key_if_needed(&var_name, scope, ctx);
    retain_literals_in_scope(&var_name, scope, &keep, admitted, ctx);
}

/// The variable an ordering comparison reads through an increment or a
/// decrement, and how far the variable has moved past the value compared.
///
/// The condition has already run when it narrows, so `--$i > 0` compared
/// the value `$i` now holds, while `$i-- > 0` compared the one before the
/// step: `$i` itself is now one less, and above `-1`.
fn stepped_subject<'e>(expr: &'e Expression<'e>) -> (&'e Expression<'e>, i64) {
    match unwrap_parens(expr) {
        Expression::UnaryPrefix(prefix)
            if matches!(
                prefix.operator,
                UnaryPrefixOperator::PreIncrement(_) | UnaryPrefixOperator::PreDecrement(_)
            ) =>
        {
            (prefix.operand, 0)
        }
        Expression::UnaryPostfix(postfix) => match postfix.operator {
            UnaryPostfixOperator::PostIncrement(_) => (postfix.operand, 1),
            UnaryPostfixOperator::PostDecrement(_) => (postfix.operand, -1),
        },
        _ => (expr, 0),
    }
}

/// `bound` moved by `step`, the distance a post-increment or decrement put
/// between the value compared and what `var_name` holds now (see
/// [`stepped_subject`]), or `None` when the step is not one integer's
/// distance: only an integer steps by exactly one (`null--` stays `null`).
fn step_bound(
    bound: i64,
    step: i64,
    var_name: &str,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
) -> Option<i64> {
    if step == 0 {
        return Some(bound);
    }
    seed_synthetic_key_if_needed(var_name, scope, ctx);
    let types = scope.get(var_name);
    let all_ints = !types.is_empty()
        && types.iter().all(|rt| {
            rt.type_string
                .union_members()
                .iter()
                .all(|member| member.is_int_subtype())
        });
    if !all_ints {
        return None;
    }
    bound.checked_add(step)
}

/// Exhaust a subject ordered against a value at an end of PHP's ordering
/// when the comparison cannot come out the way the branch says it did.
///
/// Nothing is smaller than `null` or `false` (PHP orders them against a
/// string as `''` and against anything else as `false`), and nothing is
/// bigger than `true`, so `$x < null` and `$x > true` never hold, and
/// `$x >= false` always does.  The empty string is the smallest string,
/// which settles `$s < ''` for a subject holding only strings and `null`.
pub(super) fn apply_end_of_order_narrowing(
    condition: &Expression<'_>,
    scope: &mut ScopeState,
    ctx: &ForwardWalkCtx<'_>,
    truthy: bool,
) {
    use std::cmp::Ordering;

    let (inner, negated) = condition_facts::unwrap_condition_negation(condition);
    let Expression::Binary(bin) = inner else {
        return;
    };
    let Some(comparison) = Comparison::of(&bin.operator) else {
        return;
    };
    if matches!(comparison, Comparison::Equal | Comparison::NotEqual) {
        return;
    }
    enum End {
        Bottom,
        Top,
        EmptyString,
    }
    let end_of = |expr: &Expression<'_>| match unwrap_parens(expr) {
        Expression::Literal(Literal::True(_)) => Some(End::Top),
        Expression::Literal(Literal::False(_)) => Some(End::Bottom),
        Expression::Literal(Literal::String(s))
            if s.value.is_some_and(|value| value.is_empty()) =>
        {
            Some(End::EmptyString)
        }
        e if is_null_expr(e) => Some(End::Bottom),
        _ => None,
    };
    let (subject, comparison, end) = match (end_of(bin.rhs), end_of(bin.lhs)) {
        (Some(end), _) => (bin.lhs, comparison, end),
        (_, Some(end)) => (bin.rhs, comparison.flipped(), end),
        _ => return,
    };
    let Some(var_name) = expr_to_subject(subject) else {
        return;
    };
    seed_synthetic_key_if_needed(&var_name, scope, ctx);
    let types = scope.get(&var_name);
    if types.is_empty() {
        return;
    }
    if matches!(end, End::EmptyString)
        && !types.iter().all(|rt| {
            rt.type_string
                .union_members()
                .iter()
                .all(|member| member.is_null() || member.is_string_subtype())
        })
    {
        return;
    }
    // The ways the subject can order against the end.
    let orderings = match end {
        End::Top => [Ordering::Less, Ordering::Equal],
        End::Bottom | End::EmptyString => [Ordering::Equal, Ordering::Greater],
    };
    let holds = truthy != negated;
    if !orderings
        .into_iter()
        .any(|ordering| comparison.admits(ordering) == holds)
    {
        mark_exhausted(&var_name, scope);
    }
}

/// How two number literals order, comparing two integers exactly and
/// anything else as floats.  `None` when either is not a number.
fn compare_numbers(a: &LiteralValue, b: &LiteralValue) -> Option<std::cmp::Ordering> {
    if let (Some(a), Some(b)) = (a.parse_i64(), b.parse_i64()) {
        return Some(a.cmp(&b));
    }
    let as_float = |value: &LiteralValue| match value {
        LiteralValue::Int(_) => value.parse_i64().map(|n| n as f64),
        LiteralValue::Float(_) => value.parse_f64(),
        LiteralValue::String(_) => None,
    };
    as_float(a)?.partial_cmp(&as_float(b)?)
}

/// Drop the literal alternatives `keep` rejects from a subject's types,
/// and cut its integer types down to `ints`, exhausting it when nothing is
/// left.
fn retain_literals_in_scope(
    var_name: &str,
    scope: &mut ScopeState,
    keep: &impl Fn(&LiteralValue) -> bool,
    ints: Option<IntInterval>,
    ctx: &ForwardWalkCtx<'_>,
) {
    let types = scope.get(var_name);
    let mut changed = false;
    let mut narrowed = Vec::with_capacity(types.len());
    for rt in types {
        match filter_literal_members(&rt.type_string, keep, ints) {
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
    // Nothing left means the branch cannot run with what the subject holds.
    if narrowed.is_empty() {
        mark_exhausted(var_name, scope);
    } else {
        scope.set(var_name, narrowed);
        write_offset_into_enclosing_shapes(var_name, scope, ctx);
    }
}

/// `ty` with the literal alternatives `keep` rejects removed and its
/// integer types cut down to `ints`, or `None` when that leaves nothing.
fn filter_literal_members(
    ty: &PhpType,
    keep: &impl Fn(&LiteralValue) -> bool,
    ints: Option<IntInterval>,
) -> Option<PhpType> {
    match ty.kind() {
        TypeKind::Union(members) => refine_union_members(ty, members, |member| {
            filter_literal_members(member, keep, ints)
        }),
        TypeKind::Nullable(inner) => Some(match filter_literal_members(inner, keep, ints) {
            Some(kept) => PhpType::nullable(kept),
            None => PhpType::null(),
        }),
        _ => match ty.as_literal() {
            Some(literal) if !keep(literal) => None,
            Some(_) => Some(ty.clone()),
            None => match ints.zip(IntInterval::of_int(ty)) {
                Some((admitted, held)) => {
                    let narrowed = held.intersect(admitted)?;
                    Some(if narrowed == held {
                        ty.clone()
                    } else {
                        narrowed.into_type()
                    })
                }
                None => Some(ty.clone()),
            },
        },
    }
}

/// Apply [`refine_non_empty_in_scope`]'s rule to one `PhpType`, returning
/// `None` when every member was the empty value being ruled out.
pub(super) fn refine_non_empty_type(ty: &PhpType, empty: EmptyValue) -> Option<PhpType> {
    if let TypeKind::Union(members) = ty.kind() {
        return refine_union_members(ty, members, |member| refine_non_empty_type(member, empty));
    }
    if let TypeKind::Nullable(inner) = ty.kind() {
        return Some(
            refine_non_empty_type(inner, empty).map_or_else(PhpType::null, PhpType::nullable),
        );
    }
    if let Some(left) = ty.mixed_without(&empty.value()) {
        return Some(left);
    }

    match empty {
        EmptyValue::String => {
            if ty
                .as_literal()
                .and_then(LiteralValue::string_content)
                .as_deref()
                == Some("")
            {
                return None;
            }
            let TypeKind::Named(name) = ty.kind() else {
                return Some(ty.clone());
            };
            Some(match name.as_str() {
                "string" => PhpType::non_empty_string(),
                "lowercase-string" => PhpType::non_empty_lowercase_string(),
                "uppercase-string" => PhpType::non_empty_uppercase_string(),
                "literal-string" => PhpType::non_empty_literal_string(),
                // `array-key` is accepted where a `string` is expected, and so
                // is what is left of it once `''` is ruled out.
                "array-key" => PhpType::benevolent(PhpType::union(vec![
                    PhpType::int(),
                    PhpType::non_empty_string(),
                ])),
                _ => ty.clone(),
            })
        }
        EmptyValue::Array => match ty.kind() {
            TypeKind::ArrayShape(entries, _) if entries.is_empty() => None,
            _ => Some(ty.non_empty_array_form()),
        },
    }
}

/// Apply [`refine_empty_in_scope`]'s rule to one `PhpType`, returning
/// `None` when the type cannot hold the empty value at all.
pub(super) fn refine_empty_type(ty: &PhpType, empty: EmptyValue) -> Option<PhpType> {
    if let TypeKind::Union(members) = ty.kind() {
        return refine_union_members(ty, members, |member| refine_empty_type(member, empty));
    }
    if let TypeKind::Nullable(inner) = ty.kind() {
        return Some(refine_empty_type(inner, empty).map_or_else(PhpType::null, PhpType::nullable));
    }

    match empty {
        EmptyValue::String => {
            if let Some(content) = ty.as_literal().and_then(LiteralValue::string_content) {
                return content.is_empty().then(|| ty.clone());
            }
            match ty.kind() {
                TypeKind::Named(name) => match name.to_ascii_lowercase().as_str() {
                    "string" | "literal-string" | "lowercase-string" | "uppercase-string"
                    | "array-key" => Some(PhpType::literal_string_value("")),
                    "non-empty-string"
                    | "non-falsy-string"
                    | "truthy-string"
                    | "numeric-string"
                    | "non-empty-literal-string"
                    | "non-empty-lowercase-string"
                    | "non-empty-uppercase-string" => None,
                    _ => Some(ty.clone()),
                },
                _ => Some(ty.clone()),
            }
        }
        EmptyValue::Array => {
            if !ty.is_array_like() {
                return Some(ty.clone());
            }
            if ty.is_provably_non_empty() {
                return None;
            }
            Some(PhpType::array_shape(Vec::new()))
        }
    }
}
