//! What a query's result methods return: the rows its type carries,
//! hydrated the way the method and the hydration mode ask for.

use crate::php_type::{PhpType, TypeKind};

use super::{ABSTRACT_QUERY, QUERY};

/// `AbstractQuery::HYDRATE_OBJECT`.
const HYDRATE_OBJECT: i64 = 1;

/// `AbstractQuery::HYDRATE_SIMPLEOBJECT`.
const HYDRATE_SIMPLEOBJECT: i64 = 5;

/// The hydration mode a value of type `ty` is, when it is one.
pub(crate) fn hydration_mode(ty: &PhpType) -> Option<i64> {
    ty.as_literal()?.parse_i64()
}

/// The position of the hydration mode argument of each result method, and
/// whether the method hydrates objects when it is left out.
fn hydration_argument(method: &str) -> Option<(usize, bool)> {
    const METHODS: &[(&str, usize, bool)] = &[
        ("getResult", 0, true),
        ("toIterable", 1, true),
        ("execute", 1, false),
        ("executeIgnoreQueryCache", 1, false),
        ("executeUsingQueryCache", 1, false),
        ("getOneOrNullResult", 0, false),
        ("getSingleResult", 0, false),
    ];
    METHODS
        .iter()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(method))
        .map(|&(_, index, defaults_to_object)| (index, defaults_to_object))
}

/// The parameter name of each result method's hydration mode argument.
pub(crate) const HYDRATION_MODE_PARAMETER: &str = "hydrationMode";

/// Whether `method` is a result method whose type the query's `TResult`
/// decides, and where its hydration mode argument is.
pub(crate) fn result_method(method: &str) -> Option<usize> {
    hydration_argument(method).map(|(index, _)| index)
}

/// The `TKey` and `TResult` a query type carries.  A single type argument
/// is `TResult` of a query with no `INDEX BY`, the way PHPStan's Doctrine
/// extension reads `Query<T>`.
fn query_arguments(ty: &PhpType) -> Option<(PhpType, PhpType)> {
    let TypeKind::Generic(generic) = ty.kind() else {
        return None;
    };
    if !generic.name.eq_ignore_ascii_case(QUERY)
        && !generic.name.eq_ignore_ascii_case(ABSTRACT_QUERY)
    {
        return None;
    }
    match generic.args.as_slice() {
        [result] => Some((PhpType::null(), result.clone())),
        [key, result] => Some((key.clone(), result.clone())),
        _ => None,
    }
}

/// Whether `receiver` is a query that carries its `TKey` and `TResult`,
/// which a result method's type can be read from.
pub(crate) fn carries_result(receiver: &PhpType) -> bool {
    receiver
        .union_members()
        .iter()
        .all(|member| query_arguments(member).is_some())
}

/// What the result method `method` returns on a query of type `receiver`
/// in the hydration mode `mode` (`None` when the call leaves it out,
/// `Some(None)` when it passes one that is not known), or `None` when the
/// method's declared type is all that is known.  `is_class` says whether a
/// name is a class, as opposed to a template parameter with no bound.
pub(crate) fn hydrated_result(
    method: &str,
    receiver: &PhpType,
    mode: Option<Option<i64>>,
    is_class: &dyn Fn(&str) -> bool,
) -> Option<PhpType> {
    let (_, defaults_to_object) = hydration_argument(method)?;
    let mut types = Vec::new();
    for member in receiver.union_members() {
        let (key, result) = query_arguments(member)?;
        if !result.is_void() && !is_known_result(&result, is_class) {
            return None;
        }
        types.push(hydrated_member(
            method,
            key,
            result,
            mode,
            defaults_to_object,
        )?);
    }
    (!types.is_empty()).then(|| PhpType::union(types))
}

fn hydrated_member(
    method: &str,
    key: PhpType,
    result: PhpType,
    mode: Option<Option<i64>>,
    defaults_to_object: bool,
) -> Option<PhpType> {
    if result.is_void() {
        // An `UPDATE` or `DELETE`: every method gives the affected rows.
        return Some(PhpType::int_range("0", "max"));
    }
    let mode = match mode {
        None if defaults_to_object => HYDRATE_OBJECT,
        None => return None,
        Some(mode) => mode?,
    };
    match mode {
        HYDRATE_OBJECT => {}
        HYDRATE_SIMPLEOBJECT if is_objects(&result) => {}
        _ => return None,
    }
    let is = |name: &str| method.eq_ignore_ascii_case(name);
    Some(if is("getSingleResult") {
        result
    } else if is("getOneOrNullResult") {
        PhpType::union(vec![result, PhpType::null()])
    } else if is("toIterable") {
        let key = if key.is_null() { PhpType::int() } else { key };
        PhpType::generic("iterable", vec![key, result])
    } else if key.is_null() {
        PhpType::list(result)
    } else {
        PhpType::generic("array", vec![key, result])
    })
}

/// Whether `result` says what a row is: not `mixed`, and not a template
/// parameter that could stand for the `void` of an `UPDATE` or `DELETE`.
/// A template parameter bounded by rows reads as its bound.
fn is_known_result(result: &PhpType, is_class: &dyn Fn(&str) -> bool) -> bool {
    result.union_members().iter().all(|member| {
        if let Some((_, bound)) = member.as_template_param() {
            return is_known_result(bound, is_class);
        }
        is_known_row(member, is_class)
    })
}

fn is_known_row(member: &PhpType, is_class: &dyn Fn(&str) -> bool) -> bool {
    match member.kind() {
        TypeKind::Named(name) if crate::php_type::is_keyword_type(name.as_str()) => {
            !name.eq_ignore_ascii_case("mixed") && !name.eq_ignore_ascii_case("void")
        }
        TypeKind::Named(name) => is_class(name.as_str()),
        TypeKind::ArrayShape(..) | TypeKind::Generic(_) => true,
        _ => false,
    }
}

/// Whether every member of `result` is an object, which is all
/// `HYDRATE_SIMPLEOBJECT` hydrates.
fn is_objects(result: &PhpType) -> bool {
    result.union_members().iter().all(|member| {
        matches!(member.kind(), TypeKind::Named(name)
            if !crate::php_type::is_keyword_type(name.as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hydration() {
        let query = PhpType::parse("Doctrine\\ORM\\Query<null, App\\User>");
        let class = |_: &str| true;
        let get = |method: &str, mode| {
            hydrated_result(method, &query, mode, &class).map(|t| t.to_string())
        };
        assert_eq!(get("getResult", None).as_deref(), Some("list<App\\User>"));
        assert_eq!(get("getSingleResult", None), None);
        assert_eq!(
            get("getOneOrNullResult", Some(Some(1))).as_deref(),
            Some("App\\User|null")
        );
        assert_eq!(get("getResult", Some(Some(2))), None);
        assert_eq!(get("getResult", Some(None)), None);
        let indexed = PhpType::parse("Doctrine\\ORM\\Query<string, App\\User>");
        assert_eq!(
            hydrated_result("toIterable", &indexed, None, &class).map(|t| t.to_string()),
            Some("iterable<string, App\\User>".to_string())
        );
        let void = PhpType::parse("Doctrine\\ORM\\Query<void, void>");
        assert_eq!(
            hydrated_result("execute", &void, None, &class).map(|t| t.to_string()),
            Some("int<0, max>".to_string())
        );
        let mixed = PhpType::parse("Doctrine\\ORM\\Query<mixed>");
        assert_eq!(hydrated_result("getResult", &mixed, None, &class), None);
        let template = PhpType::parse("Doctrine\\ORM\\Query<T>");
        assert_eq!(
            hydrated_result("getResult", &template, None, &|_| false),
            None
        );
    }
}
