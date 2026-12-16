//! `array_change_key_case()`.

use crate::php_type::{PhpType, ShapeEntry, TypeKind, canonical_int_key};

use super::{
    ArrayFuncArgs, explicit_key_shape_entries, generic_array_parts, literal_key_union,
    shape_with_implicit_keys,
};

/// `CASE_LOWER` and `CASE_UPPER`.
const CASE_LOWER: i64 = 0;

const CASE_UPPER: i64 = 1;

/// `array_change_key_case()`: the same entries with every string key
/// lower- or upper-cased.
///
/// A mode that may be either gives the keys of both. `None` when two keys
/// of a shape would collide, or the input is not an array this reads.
pub(super) fn array_change_key_case_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let modes: Vec<i64> = if args.has_arg(1) {
        match args.arg_atom_text(1).as_deref() {
            Some("CASE_LOWER") => vec![CASE_LOWER],
            Some("CASE_UPPER") => vec![CASE_UPPER],
            _ => match args
                .arg_raw_type(1)
                .as_ref()
                .and_then(|t| t.as_literal()?.parse_i64())
            {
                Some(mode @ (CASE_LOWER | CASE_UPPER)) => vec![mode],
                _ => vec![CASE_LOWER, CASE_UPPER],
            },
        }
    } else {
        vec![CASE_LOWER]
    };
    let input = args.arg_raw_type(0)?;
    if let TypeKind::ArrayShape(..) = input.kind() {
        let entries = explicit_key_shape_entries(&input)?;
        if let [mode] = modes.as_slice() {
            let mut changed: Vec<ShapeEntry> = Vec::with_capacity(entries.len());
            for entry in entries {
                let key = entry.key.as_deref()?;
                let key = if canonical_int_key(key).is_some() {
                    key.to_string()
                } else {
                    change_case(key, *mode)
                };
                if changed
                    .iter()
                    .any(|e| e.key.as_deref() == Some(key.as_str()))
                {
                    return None;
                }
                changed.push(ShapeEntry {
                    key: Some(key),
                    ..entry
                });
            }
            return Some(shape_with_implicit_keys(changed));
        }
        let non_empty = entries.iter().any(|entry| !entry.optional);
        let mut keys: Vec<PhpType> = Vec::new();
        for entry in &entries {
            let key = crate::php_type::shape_key_literal(entry.key.as_deref()?)?;
            for &mode in &modes {
                let changed = change_key_type_case(&key, mode)?;
                if !keys.contains(&changed) {
                    keys.push(changed);
                }
            }
        }
        let values =
            PhpType::join_runtime_value_types(entries.into_iter().map(|e| e.value_type).collect());
        let name = if non_empty {
            "non-empty-array"
        } else {
            "array"
        };
        return Some(PhpType::generic(
            name,
            vec![literal_key_union(keys)?, values],
        ));
    }
    let (form, key, value) = generic_array_parts(&input)?;
    let Some(key) = key else {
        return Some(input);
    };
    let mut keys: Vec<PhpType> = Vec::new();
    for &mode in &modes {
        let changed = if let [_] = modes.as_slice() {
            change_key_type_case(&key, mode)?
        } else {
            unknown_case_key_type(&key)?
        };
        if !keys.contains(&changed) {
            keys.push(changed);
        }
    }
    Some(PhpType::generic(
        form.name(form.is_non_empty()),
        vec![PhpType::union(keys), value],
    ))
}

fn change_case(key: &str, mode: i64) -> String {
    // PHP changes the case of ASCII letters only.
    if mode == CASE_UPPER {
        key.to_ascii_uppercase()
    } else {
        key.to_ascii_lowercase()
    }
}

/// A key type with its strings in the case `mode` asks for: a literal is
/// recased, and any other string keeps its emptiness but takes the case.
fn change_key_type_case(key: &PhpType, mode: i64) -> Option<PhpType> {
    let case = if mode == CASE_UPPER {
        "uppercase-string"
    } else {
        "lowercase-string"
    };
    let members: Vec<PhpType> = key
        .union_members()
        .into_iter()
        .map(|member| {
            if member.is_int_subtype() {
                return Some(member.clone());
            }
            if let Some(content) = member.as_literal().and_then(|l| l.string_content()) {
                return Some(PhpType::literal_string_value(change_case(&content, mode)));
            }
            if member.is_array_key() {
                return Some(PhpType::union(vec![
                    PhpType::int(),
                    PhpType::named(crate::atom::atom(case)),
                ]));
            }
            if !member.is_string_subtype() {
                return None;
            }
            let mut parts: Vec<PhpType> = string_emptiness(member).into_iter().collect();
            parts.push(PhpType::named(crate::atom::atom(case)));
            Some(if parts.len() == 1 {
                parts.pop()?
            } else {
                PhpType::intersection(parts)
            })
        })
        .collect::<Option<_>>()?;
    Some(PhpType::union(members))
}

/// A key type whose strings may come out in either case: a literal gives
/// both spellings, and any other string keeps only its emptiness.
fn unknown_case_key_type(key: &PhpType) -> Option<PhpType> {
    let mut members: Vec<PhpType> = Vec::new();
    for member in key.union_members() {
        if member.is_int_subtype() || member.is_array_key() {
            members.push(member.clone());
        } else if member.as_literal().is_some() {
            for mode in [CASE_LOWER, CASE_UPPER] {
                members.push(change_key_type_case(member, mode)?);
            }
        } else if member.is_string_subtype() {
            members.push(string_emptiness(member).unwrap_or_else(PhpType::string));
        } else {
            return None;
        }
    }
    Some(PhpType::union(members))
}

/// `non-falsy-string` or `non-empty-string` when a string type promises
/// it, which changing the case of its letters keeps.
fn string_emptiness(ty: &PhpType) -> Option<PhpType> {
    let names = ["non-falsy-string", "truthy-string", "non-empty-string"];
    let has = |name: &str| match ty.kind() {
        TypeKind::Named(n) => {
            n.eq_ignore_ascii_case(name)
                || (name == "non-empty-string"
                    && (n.eq_ignore_ascii_case("non-empty-lowercase-string")
                        || n.eq_ignore_ascii_case("non-empty-uppercase-string")))
        }
        TypeKind::Intersection(members) => members
            .iter()
            .any(|m| matches!(m.kind(), TypeKind::Named(n) if n.eq_ignore_ascii_case(name))),
        _ => false,
    };
    if has(names[0]) || has(names[1]) {
        Some(PhpType::named(crate::atom::atom("non-falsy-string")))
    } else if has(names[2]) {
        Some(PhpType::non_empty_string())
    } else {
        None
    }
}
