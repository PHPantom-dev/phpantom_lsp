//! The types unary prefix operators produce: casts, `!`, `~`, the signs
//! `-`/`+`, and the numeric step of `++`/`--`.

use mago_syntax::cst::{Expression, unary};

use crate::atom::atom;
use std::sync::Arc;

use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::{LiteralValue, PhpType, ShapeEntry, TypeKind, with_keyword_lowercase};
use crate::types::{
    ClassInfo, ClassLikeKind, MAX_INHERITANCE_DEPTH, PropertyInfo, ResolvedType, Visibility,
};
use crate::virtual_members::ResolvedClassCache;

use super::arithmetic::OverloadedNumber;
use super::scalar_fold;
use crate::type_engine::type_ops::int_interval::{self, IntInterval};

/// The type a unary prefix expression produces, for the operators whose
/// result is determined by the operator plus (for `(object)`, `~` and the
/// signs) the operand type.
///
/// A cast, sign or `~` of an operand that holds one known scalar folds to
/// the value PHP computes (`(int) '1'` is `1`, `~1` is `-2`, `-(1)` is
/// `-1`). `resolve_operand` is always called for `(string)`, `(object)`,
/// `(array)`, `~`, `-` and `+`, and for the other casts only when `operand`
/// is cheap to resolve (a literal, variable, or constant), so an `(int)`
/// cast of a call pays nothing for it.
///
/// `class_loader` and `cache` are used by `(string)` to read the type an
/// object's `__toString()` declares.
///
/// Returns `None` for `@`, `&`, `++` and `--`, whose result is the
/// operand's own type or its numeric step, which the caller works out.
pub(crate) fn unary_prefix_result_type(
    operator: &unary::UnaryPrefixOperator<'_>,
    operand: &Expression<'_>,
    resolve_operand: impl FnOnce() -> Vec<ResolvedType>,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> Option<PhpType> {
    use unary::UnaryPrefixOperator;

    match operator {
        UnaryPrefixOperator::Not(_) => return Some(PhpType::bool()),
        UnaryPrefixOperator::Negation(_) | UnaryPrefixOperator::Plus(_) => {
            let negated = matches!(operator, UnaryPrefixOperator::Negation(_));
            let resolved = resolve_operand();
            // PHP compiles a sign as a multiplication by `-1` or `1`, which
            // `GMP` and `BcMath\Number` overload.
            if let Some(class) = OverloadedNumber::of_operand(&resolved) {
                return Some(class.to_type());
            }
            return Some(signed_numeric_type(&resolved, negated));
        }
        UnaryPrefixOperator::BitwiseNot(_) => {
            return Some(bitwise_not_result_type(&resolve_operand()));
        }
        _ => {}
    }
    let kind = CastKind::of(operator)?;
    Some(cast_expression_type(
        kind,
        operand,
        resolve_operand,
        class_loader,
        cache,
    ))
}

/// The type converting the expression `operand` with `kind` produces, for
/// a cast and for the `intval()` / `strval()` family alike.
///
/// `(int)`, `(float)` and `(bool)` of anything but a cheap operand (or one
/// whose syntax decides the conversion) are decided without it, so an
/// `(int)` cast of a call pays nothing for resolving the call.
pub(super) fn cast_expression_type(
    kind: CastKind,
    operand: &Expression<'_>,
    resolve_operand: impl FnOnce() -> Vec<ResolvedType>,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> PhpType {
    if matches!(kind, CastKind::Int | CastKind::Float | CastKind::Bool)
        && let Some(ty) = syntactic_operand_type(operand)
    {
        return cast_result_type(
            kind,
            vec![ResolvedType::from_type_string(ty)],
            class_loader,
            cache,
        );
    }
    // A `new` expression resolves to its class without walking anything.
    if matches!(kind, CastKind::Int | CastKind::Float | CastKind::Bool)
        && !scalar_fold::is_cheap_scalar_operand(operand)
        && !matches!(operand, Expression::Instantiation(_))
    {
        return match kind {
            CastKind::Int => PhpType::int(),
            CastKind::Float => PhpType::float(),
            _ => PhpType::bool(),
        };
    }
    cast_result_type(kind, resolve_operand(), class_loader, cache)
}

/// The type of an operand its syntax alone decides as far as a numeric or
/// boolean conversion cares, so the cast need not resolve it: a comparison
/// or logical operator is a `bool`, an array literal is empty or not by its
/// entries, and a closure is a `Closure`.
fn syntactic_operand_type(operand: &Expression<'_>) -> Option<PhpType> {
    use mago_syntax::cst::{ArrayElement, BinaryOperator};

    let non_empty = |mut elements: std::slice::Iter<'_, ArrayElement<'_>>| {
        if elements.len() == 0 {
            return Some(PhpType::array_shape(Vec::new()));
        }
        elements
            .all(|element| matches!(element, ArrayElement::KeyValue(_) | ArrayElement::Value(_)))
            .then(|| PhpType::named(atom("non-empty-array")))
    };
    match operand {
        Expression::Parenthesized(inner) => syntactic_operand_type(inner.expression),
        Expression::Binary(binary)
            if !matches!(binary.operator, BinaryOperator::Spaceship(_))
                && (binary.operator.is_comparison()
                    || binary.operator.is_logical()
                    || binary.operator.is_instanceof()) =>
        {
            Some(PhpType::bool())
        }
        Expression::UnaryPrefix(prefix)
            if matches!(prefix.operator, unary::UnaryPrefixOperator::Not(_)) =>
        {
            Some(PhpType::bool())
        }
        Expression::Array(array) => non_empty(array.elements.as_slice().iter()),
        Expression::LegacyArray(array) => non_empty(array.elements.as_slice().iter()),
        Expression::Closure(_) | Expression::ArrowFunction(_) => {
            Some(PhpType::named(atom("Closure")))
        }
        _ => None,
    }
}

/// The scalar, array, object and `null` conversions a cast or `settype()`
/// performs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CastKind {
    Int,
    Float,
    String,
    Bool,
    Array,
    Object,
    Null,
}

impl CastKind {
    fn of(operator: &unary::UnaryPrefixOperator<'_>) -> Option<Self> {
        use unary::UnaryPrefixOperator;
        Some(match operator {
            UnaryPrefixOperator::IntCast(..) | UnaryPrefixOperator::IntegerCast(..) => Self::Int,
            UnaryPrefixOperator::FloatCast(..)
            | UnaryPrefixOperator::DoubleCast(..)
            | UnaryPrefixOperator::RealCast(..) => Self::Float,
            UnaryPrefixOperator::StringCast(..) | UnaryPrefixOperator::BinaryCast(..) => {
                Self::String
            }
            UnaryPrefixOperator::BoolCast(..) | UnaryPrefixOperator::BooleanCast(..) => Self::Bool,
            UnaryPrefixOperator::ArrayCast(..) => Self::Array,
            UnaryPrefixOperator::ObjectCast(..) => Self::Object,
            UnaryPrefixOperator::UnsetCast(..) => Self::Null,
            _ => return None,
        })
    }

    /// The conversion `settype()` performs for a type name it accepts.
    pub(crate) fn of_settype_name(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "int" | "integer" => Self::Int,
            "float" | "double" => Self::Float,
            "string" => Self::String,
            "bool" | "boolean" => Self::Bool,
            "array" => Self::Array,
            "object" => Self::Object,
            "null" => Self::Null,
            _ => return None,
        })
    }

    /// Every conversion `settype()` can perform.
    pub(crate) const ALL: [Self; 7] = [
        Self::Int,
        Self::Float,
        Self::String,
        Self::Bool,
        Self::Array,
        Self::Object,
        Self::Null,
    ];
}

/// The type converting a value of the resolved `operand` type with `kind`
/// produces. An operand holding one known scalar folds to the value PHP
/// computes (`(int) '1'` is `1`).
pub(crate) fn cast_result_type(
    kind: CastKind,
    operand: Vec<ResolvedType>,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> PhpType {
    if let Some(folded) = scalar_fold::single_scalar(&operand)
        .and_then(|scalar| scalar_fold::fold_cast(kind, &scalar))
    {
        return folded;
    }
    match kind {
        CastKind::Int => int_cast_type(&operand),
        CastKind::Float => float_cast_type(&operand),
        CastKind::String => string_cast_type(&operand, class_loader, cache),
        CastKind::Bool => bool_cast_type(&operand),
        CastKind::Array => array_cast_type(operand, class_loader, cache),
        CastKind::Object => {
            object_cast_type((!operand.is_empty()).then(|| ResolvedType::types_joined(&operand)))
        }
        CastKind::Null => PhpType::named(atom("null")),
    }
}

/// The type `(int)` gives an operand of the resolved type: an integer
/// keeps its range, `null`, `bool` and arrays become the `0` or `1` PHP
/// converts them to, and anything else gives a plain `int`.
fn int_cast_type(operand: &[ResolvedType]) -> PhpType {
    if operand.is_empty() {
        return PhpType::int();
    }
    let joined = ResolvedType::types_joined(operand);
    let null = PhpType::null();
    let members: Vec<&PhpType> = match joined.kind() {
        TypeKind::Nullable(inner) => {
            let mut members = inner.union_members();
            members.push(&null);
            members
        }
        _ => joined.union_members(),
    };
    let mut cast: Vec<PhpType> = Vec::with_capacity(members.len());
    for member in members {
        if IntInterval::of_int(member).is_some() {
            cast.push(member.clone());
        } else if let Some(interval) = IntInterval::of_operand(member) {
            // Past the integers, only `null`, `false`, `true` and `bool`
            // have an interval, so this is `0`, `1`, or both.
            cast.extend(
                [interval.min, interval.max]
                    .into_iter()
                    .flatten()
                    .map(|value| PhpType::literal_int(value.to_string())),
            );
        } else if member.is_array_like() {
            cast.extend(truthiness_numbers(member, |n| {
                PhpType::literal_int(n.to_string())
            }));
        } else {
            return PhpType::int();
        }
    }
    PhpType::union(cast)
}

/// `0` and `1` (through `number`) for the values of `member` that are
/// falsy and truthy: an array casts to a number by whether it is empty.
fn truthiness_numbers(member: &PhpType, number: impl Fn(u8) -> PhpType) -> Vec<PhpType> {
    match member.truthiness() {
        Some(truthy) => vec![number(u8::from(truthy))],
        None => vec![number(0), number(1)],
    }
}

/// The members of a resolved operand, with a nullable's `null` spelled out.
fn operand_members(operand: &[ResolvedType]) -> Vec<PhpType> {
    let joined = ResolvedType::types_joined(operand);
    match joined.kind() {
        TypeKind::Nullable(inner) => {
            let mut members: Vec<PhpType> = inner.union_members().into_iter().cloned().collect();
            members.push(PhpType::null());
            members
        }
        _ => joined.union_members().into_iter().cloned().collect(),
    }
}

/// The type `(float)` gives an operand of the resolved type: `null`,
/// `bool` and arrays become the `0.0` or `1.0` PHP converts them to, and
/// anything else gives a plain `float`.
fn float_cast_type(operand: &[ResolvedType]) -> PhpType {
    if operand.is_empty() {
        return PhpType::float();
    }
    let float = |n: u8| PhpType::literal_float(format!("{n}.0"));
    let mut cast: Vec<PhpType> = Vec::new();
    for member in operand_members(operand) {
        let converts_by_truthiness = member.is_null()
            || member.is_bool()
            || member.is_true()
            || member.is_false()
            || (member.is_array_like() && !member.is_iterable());
        if converts_by_truthiness {
            cast.extend(truthiness_numbers(&member, float));
        } else {
            return PhpType::float();
        }
    }
    PhpType::union(cast)
}

/// The type `(bool)` gives an operand of the resolved type: `true` or
/// `false` for each member whose truthiness is known, else `bool`.
fn bool_cast_type(operand: &[ResolvedType]) -> PhpType {
    if operand.is_empty() {
        return PhpType::bool();
    }
    let mut cast: Vec<PhpType> = Vec::new();
    for member in operand_members(operand) {
        match member.truthiness() {
            Some(true) => cast.push(PhpType::true_()),
            Some(false) => cast.push(PhpType::false_()),
            None => return PhpType::bool(),
        }
    }
    PhpType::union(cast)
}

/// The type unary `-` (`negated`) or `+` produces: the operand's numeric
/// type with the sign applied, or `int|float` when the operand is not
/// known to be numeric.
fn signed_numeric_type(operand: &[ResolvedType], negated: bool) -> PhpType {
    (!operand.is_empty())
        .then(|| ResolvedType::types_joined(operand))
        .and_then(|ty| apply_numeric_sign(&ty, negated))
        .unwrap_or_else(|| PhpType::union(vec![PhpType::int(), PhpType::float()]))
}

/// Apply unary `+` or `-` to an already-resolved numeric type.
///
/// Exact literal members remain exact; negating a literal `PHP_INT_MIN`
/// overflows and gives up rather than reporting a wrong value. A broad
/// integer stays an integer, matching PHPStan: modelling the one input that
/// overflows to a float would cost precision on every other negation.
/// Any non-numeric branch makes the result unknown.
fn apply_numeric_sign(ty: &PhpType, negated: bool) -> Option<PhpType> {
    match ty.kind() {
        TypeKind::Literal(value) => match &**value {
            LiteralValue::Int(_) => {
                let value = value.parse_i64()?;
                let value = if negated { value.checked_neg()? } else { value };
                Some(PhpType::literal_int(value.to_string()))
            }
            LiteralValue::Float(raw) => {
                let raw = raw.trim();
                let signed = if negated {
                    if let Some(rest) = raw.strip_prefix('-') {
                        rest.to_string()
                    } else if let Some(rest) = raw.strip_prefix('+') {
                        format!("-{rest}")
                    } else {
                        format!("-{raw}")
                    }
                } else {
                    raw.strip_prefix('+').unwrap_or(raw).to_string()
                };
                Some(PhpType::literal_float(signed))
            }
            // A numeric string reads as the number it spells (`-'1'` is
            // `-1`); any other string warns or throws.
            LiteralValue::String(_) => value
                .numeric_string_value()
                .and_then(|number| apply_numeric_sign(&PhpType::literal(number), negated)),
        },
        TypeKind::Union(members) => {
            let mut signed = Vec::with_capacity(members.len());
            for member in members {
                let member = apply_numeric_sign(member, negated)?;
                for alternative in member.union_members() {
                    if !signed.iter().any(|existing| existing == alternative) {
                        signed.push(alternative.clone());
                    }
                }
            }
            match signed.len() {
                0 => None,
                1 => signed.into_iter().next(),
                _ => Some(PhpType::union(signed)),
            }
        }
        // PHP coerces null here, but the exact result depends on runtime
        // version and diagnostics policy; keep the established conservative
        // fallback instead of silently discarding nullability.
        TypeKind::Nullable(_) => None,
        _ if ty.is_int_subtype() => Some(PhpType::int()),
        _ if ty.is_float_subtype() => Some(PhpType::float()),
        _ if ty.is_named_ci("numeric") || ty.is_named("number") => {
            Some(PhpType::union(vec![PhpType::int(), PhpType::float()]))
        }
        _ => None,
    }
}

/// `(string) $expr`, applied member by member: a string stays as it is, a
/// number becomes the numeric string it prints as, `bool` and `null` become the strings
/// PHP spells them as, and an object becomes what its `__toString()`
/// declares. Any member without a better answer makes the result `string`.
fn string_cast_type(
    operand: &[ResolvedType],
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> PhpType {
    fn cast_member(member: &PhpType, class: Option<&ClassInfo>, out: &mut Vec<PhpType>) -> bool {
        if let Some(scalar) = scalar_fold::Scalar::from_type(member)
            && let Some(cast) = scalar_fold::string_cast(&scalar)
        {
            out.extend(cast.union_members().into_iter().cloned());
            return true;
        }
        match member.kind() {
            TypeKind::Union(members) => {
                return members.iter().all(|member| cast_member(member, class, out));
            }
            TypeKind::Nullable(inner) => {
                out.push(PhpType::literal_string_value(String::new()));
                return cast_member(inner, class, out);
            }
            _ => {}
        }
        // A non-finite float spells `INF` or `NAN`, which is not numeric;
        // like PHPStan, the cast ignores that to keep every other float's
        // `numeric-string`.
        let cast = if member.is_subtype_of(&PhpType::string()) {
            member.clone()
        } else if let Some(cast) = int_interval::int_string_form(member) {
            cast
        } else if member.is_float_subtype() {
            int_interval::float_string_form()
        } else if member.is_named_ci("numeric") {
            PhpType::numeric_string()
        } else if member.is_named_ci("bool") || member.is_named_ci("boolean") {
            out.push(PhpType::literal_string_value(String::new()));
            PhpType::literal_string_value("1")
        } else if let Some(declared) = class.and_then(|class| to_string_return_type(class, member))
        {
            declared
        } else {
            return false;
        };
        out.push(cast);
        true
    }

    let mut members = Vec::new();
    for resolved in operand {
        // The class a resolved value carries belongs to its one object
        // member; with two in the same entry it is not clear which one.
        let class = resolved.class_info.as_deref().filter(|_| {
            resolved
                .type_string
                .union_members()
                .iter()
                .filter(|member| !member.is_scalar() && !member.is_null())
                .count()
                == 1
        });
        let class = class.map(|class| {
            crate::virtual_members::resolve_class_fully_maybe_cached(class, class_loader, cache)
        });
        if !cast_member(&resolved.type_string, class.as_deref(), &mut members) {
            return PhpType::string();
        }
    }
    if members.is_empty() {
        return PhpType::string();
    }
    PhpType::join_runtime_value_types(members)
}

/// The string type a class's `__toString()` declares, if it has one, with
/// the class's templates read off `object` (`Bar<Exception>`), or their
/// bounds when it names none.
fn to_string_return_type(class: &ClassInfo, object: &PhpType) -> Option<PhpType> {
    let declared = class.get_method_ci("__toString")?.return_type.as_ref()?;
    let declared = if class.template_params.is_empty() {
        declared.clone()
    } else {
        let args = match object.kind() {
            TypeKind::Generic(generic) => generic.args.as_slice(),
            _ => &[],
        };
        let mut subs = crate::inheritance::build_generic_subs(class, args);
        crate::inheritance::fill_template_bounds(class, &mut subs);
        declared.substitute(&subs)
    };
    declared
        .is_subtype_of(&PhpType::string())
        .then_some(declared)
}

/// The type `~` gives an operand of the resolved type: the value PHP
/// computes for one known integer (`~1` is `-2`), `GMP` for a `GMP`, and
/// otherwise a string for a string and an int for anything else.
pub(crate) fn bitwise_not_result_type(resolved: &[ResolvedType]) -> PhpType {
    if OverloadedNumber::of_operand(resolved) == Some(OverloadedNumber::Gmp) {
        return OverloadedNumber::Gmp.to_type();
    }
    if let Some(scalar_fold::Scalar::Int(value)) = scalar_fold::single_scalar(resolved) {
        return PhpType::literal_int((!value).to_string());
    }
    bitwise_not_type(resolved)
}

/// `~` yields a string for string operands and an int otherwise, member by
/// member, so `~(string|int)` is `string|int`.
fn bitwise_not_type(operand: &[ResolvedType]) -> PhpType {
    if operand.is_empty() {
        return PhpType::int();
    }
    let joined = ResolvedType::types_joined(operand);
    let mut results = Vec::new();
    for member in joined.union_members() {
        let result = if member.is_subtype_of(&PhpType::string()) {
            PhpType::string()
        } else {
            PhpType::int()
        };
        push_unique_type(&mut results, result);
    }
    PhpType::union(results)
}

/// The type `++`/`--` produces for a numeric operand.
///
/// The step widens a literal (`5` becomes `int`, not `6`) but stays inside
/// the operand's own domain. Non-numeric operands are left unresolved: PHP
/// increments strings alphanumerically, leaves bools and arrays untouched,
/// and treats null asymmetrically (`++null` is `1`, `--null` is `null`).
pub(super) fn stepped_numeric_type(operand: &[ResolvedType]) -> Option<PhpType> {
    if operand.is_empty() {
        return None;
    }
    let joined = ResolvedType::types_joined(operand);
    let mut stepped = Vec::new();
    for member in joined.union_members() {
        if member.is_int_subtype() {
            push_unique_type(&mut stepped, PhpType::int());
        } else if member.is_float_subtype() {
            push_unique_type(&mut stepped, PhpType::float());
        } else {
            return None;
        }
    }
    match stepped.len() {
        0 => None,
        1 => stepped.into_iter().next(),
        _ => Some(PhpType::union(stepped)),
    }
}

fn push_unique_type(types: &mut Vec<PhpType>, member: PhpType) {
    if !types.iter().any(|existing| existing == &member) {
        types.push(member);
    }
}

/// The type `(object) $expr` produces from the operand's type (`None`
/// when the operand did not resolve). An object is left as it is, an array
/// shape casts key-for-key, keeping its values as they are, a scalar
/// becomes `object{scalar: T}`, and anything else that is not an object
/// becomes `stdClass`. A cast always produces a `stdClass` instance from a
/// non-object, so a shape result keeps `stdClass`'s class identity via an
/// intersection. An operand that may be anything may also be an object of
/// any class, so the result is `object`.
pub(crate) fn object_cast_type(operand: Option<PhpType>) -> PhpType {
    let Some(operand) = operand.filter(|ty| !ty.is_mixed()) else {
        return PhpType::object();
    };
    let mut objects: Vec<PhpType> = Vec::new();
    let mut others: Vec<PhpType> = Vec::new();
    for member in operand.union_members() {
        let (member, nullable) = match member.kind() {
            TypeKind::Nullable(inner) => (inner, true),
            _ => (member, false),
        };
        if nullable {
            others.push(PhpType::null());
        }
        if member.is_object_like()
            || member
                .intersection_members()
                .iter()
                .any(|part| part.is_object_like())
        {
            objects.push(member.clone());
        } else {
            others.push(member.clone());
        }
    }
    if objects.is_empty() {
        return non_object_cast_type(operand);
    }
    if !others.is_empty() {
        objects.push(non_object_cast_type(PhpType::union(others)));
    }
    PhpType::union(objects)
}

/// [`object_cast_type`] for an operand none of whose alternatives is an
/// object.
fn non_object_cast_type(operand: PhpType) -> PhpType {
    let inner = operand.widen_scalar_literals();
    let std_class = || PhpType::named(atom("stdClass"));
    match inner.kind() {
        // `(object) []` is a `stdClass` with no properties; an `object{}`
        // shape would say the same thing in a spelling nothing else uses.
        TypeKind::ArrayShape(entries, _) if entries.is_empty() => std_class(),
        TypeKind::ArrayShape(entries, _) => {
            PhpType::intersection(vec![PhpType::object_shape(entries.to_vec()), std_class()])
        }
        _ if is_object_cast_scalar_type(&inner) => PhpType::intersection(vec![
            PhpType::object_shape(vec![ShapeEntry {
                key: Some("scalar".to_string()),
                value_type: inner.clone(),
                optional: false,
            }]),
            std_class(),
        ]),
        _ => std_class(),
    }
}

/// `(array) $expr`, applied member by member: an array stays as it is,
/// `null` becomes `[]`, and a scalar becomes the one-entry list holding it.
/// An object of exactly a user class (a final one, or one `new` built)
/// becomes the shape of its properties; any other object, or a value of
/// unknown type, is some array.
pub(crate) fn array_cast_type(
    operand: Vec<ResolvedType>,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> PhpType {
    fn cast_member(
        member: &PhpType,
        scalar: &PhpType,
        objects: &[(PhpType, PhpType)],
        out: &mut Vec<PhpType>,
    ) {
        match member.kind() {
            TypeKind::Union(members) => {
                for member in members.iter() {
                    cast_member(member, scalar, objects, out);
                }
            }
            TypeKind::Nullable(inner) => {
                cast_member(inner, scalar, objects, out);
                out.push(PhpType::array_shape(Vec::new()));
            }
            _ if member.is_null() => out.push(PhpType::array_shape(Vec::new())),
            // `iterable` may be a `Traversable`, which casts to its
            // properties rather than to the values it yields.
            _ if member.is_array_like() && !member.is_named("iterable") => {
                out.push(member.clone());
            }
            _ if member.is_subtype_of(scalar) => out.push(PhpType::array_shape(vec![ShapeEntry {
                key: None,
                value_type: member.clone(),
                optional: false,
            }])),
            _ => out.push(
                objects
                    .iter()
                    .find(|(object, _)| object == member)
                    .map_or_else(PhpType::array, |(_, shape)| shape.clone()),
            ),
        }
    }

    if operand.is_empty() {
        return PhpType::array();
    }
    let scalar = PhpType::union(vec![
        PhpType::int(),
        PhpType::float(),
        PhpType::string(),
        PhpType::bool(),
    ]);
    // The class a resolved value carries belongs to its one object member.
    let objects: Vec<(PhpType, PhpType)> = operand
        .iter()
        .filter_map(|resolved| {
            let class = resolved.class_info.as_deref()?;
            let mut objects = resolved
                .type_string
                .union_members()
                .into_iter()
                .filter(|member| !member.is_scalar() && !member.is_null());
            let object = objects.next()?;
            if objects.next().is_some() {
                return None;
            }
            let shape = object_properties_shape(class, object, class_loader, cache)?;
            Some((object.clone(), shape))
        })
        .collect();
    let mut members = Vec::new();
    cast_member(
        &ResolvedType::types_joined(&operand),
        &scalar,
        &objects,
        &mut members,
    );
    // The shape a scalar casts to adds nothing beside an array member that
    // already holds it: `string|list<string>` casts to `list<string>`.
    let keep: Vec<bool> = members
        .iter()
        .map(|member| {
            member.shape_entries().is_none()
                || !members
                    .iter()
                    .any(|other| other.shape_entries().is_none() && member.is_subtype_of(other))
        })
        .collect();
    crate::util::retain_by_mask(&mut members, &keep);
    PhpType::join_runtime_value_types(members)
}

/// The shape `(array)` gives `object`, of `class`: each instance property,
/// public ones under their name, protected ones under `"\0*\0name"` and
/// private ones under `"\0Class\0name"` for the class declaring them, with
/// the class's templates read off `object` (`Box<int>`).
///
/// Only an object known to be of exactly this class (a final one, or one
/// `new` built) has a known set of properties, since a subclass may add
/// more. Neither does a class built into PHP or extending one, which
/// exposes its internal state in ways the stubs do not describe.
fn object_properties_shape(
    class: &ClassInfo,
    object: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> Option<PhpType> {
    if !(class.is_final_for_types() || object.is_exact_class())
        || class.kind != ClassLikeKind::Class
        || class.allows_dynamic_properties
        || class.name.starts_with(crate::types::ANONYMOUS_CLASS_PREFIX)
        || crate::stubs::is_embedded_stub_class(&class.fqn())
    {
        return None;
    }
    let mut entries: Vec<ShapeEntry> = Vec::new();
    let mut push = |key: String, property: &PropertyInfo| {
        if !entries
            .iter()
            .any(|entry| entry.key.as_deref() == Some(&key))
        {
            entries.push(ShapeEntry {
                key: Some(key),
                value_type: property.type_hint.clone().unwrap_or_else(PhpType::mixed),
                optional: false,
            });
        }
    };
    let instance_properties = |class: &ClassInfo| -> Vec<Arc<PropertyInfo>> {
        crate::virtual_members::resolve_class_fully_maybe_cached(class, class_loader, cache)
            .properties
            .iter()
            .filter(|property| !property.is_static && !property.is_virtual)
            .cloned()
            .collect()
    };
    let own_properties = match object.kind() {
        TypeKind::Generic(generic) if !class.template_params.is_empty() => {
            let arg_strings: Vec<String> = generic.args.iter().map(ToString::to_string).collect();
            crate::virtual_members::resolve_class_fully_with_generics(
                class,
                class_loader,
                cache,
                &arg_strings,
                &generic.args,
            )
            .properties
            .iter()
            .filter(|property| !property.is_static && !property.is_virtual)
            .cloned()
            .collect()
        }
        _ => instance_properties(class),
    };
    for property in own_properties {
        let key = match property.visibility {
            Visibility::Public => property.name.to_string(),
            Visibility::Protected => format!("\0*\0{}", property.name),
            Visibility::Private => format!("\0{}\0{}", class.fqn(), property.name),
        };
        push(key, &property);
    }
    // A parent's private properties are not inherited as members, but the
    // object still holds them.
    let mut parent = class.parent_class;
    let mut depth = 0;
    while let Some(name) = parent {
        depth += 1;
        if depth > MAX_INHERITANCE_DEPTH {
            return None;
        }
        let ancestor = class_loader(Fqn::new(&name))?;
        if crate::stubs::is_embedded_stub_class(&ancestor.fqn()) {
            return None;
        }
        let template_params: Vec<String> = ancestor
            .template_params
            .iter()
            .map(ToString::to_string)
            .collect();
        for property in instance_properties(&ancestor) {
            if property.visibility == Visibility::Private {
                // What a subclass binds the parent's templates to is not
                // worked out here, so such a property is of unknown type.
                if property
                    .type_hint
                    .as_ref()
                    .is_some_and(|hint| hint.references_any_template_param(&template_params))
                {
                    return None;
                }
                push(
                    format!("\0{}\0{}", ancestor.fqn(), property.name),
                    &property,
                );
            }
        }
        parent = ancestor.parent_class;
    }
    Some(PhpType::array_shape(entries))
}

/// Whether `(object) $expr` on this type produces an `object{scalar: T}`
/// wrapper rather than a plain `stdClass`.
fn is_object_cast_scalar_type(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Named(name) => with_keyword_lowercase(name, |lower| {
            matches!(
                lower,
                "int"
                    | "integer"
                    | "string"
                    | "float"
                    | "double"
                    | "real"
                    | "bool"
                    | "boolean"
                    | "true"
                    | "false"
            )
        }),
        TypeKind::Union(members) => {
            !members.is_empty() && members.iter().all(is_object_cast_scalar_type)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_sign_distinguishes_number_pseudo_type_from_number_class() {
        assert_eq!(
            apply_numeric_sign(&PhpType::named(atom("number")), true),
            Some(PhpType::union(vec![PhpType::int(), PhpType::float()]))
        );
        assert_eq!(
            apply_numeric_sign(&PhpType::named(atom("Number")), true),
            None
        );
    }
}
