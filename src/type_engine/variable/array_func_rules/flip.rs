//! `array_flip()`.

use crate::php_type::{
    LiteralValue, PhpType, ShapeEntry, TypeKind, class_name_key, is_non_empty_array_name,
    is_opaque_shape_key, shape_key_literal,
};
use crate::type_engine::variable::array_shape_writes::normalize_array_key_type_keeping_literals;

use super::{ArrayFuncArgs, explicit_key_shape_entries};

/// `array_flip()` of an array shape, a generic array, or a union of them.
/// A shape's entries keep their pairing, each value becoming its key and
/// its key the value. A generic array's values become keys the way PHP
/// stores them: `'1'` is the key `1`, and a `numeric-string` may be an
/// `int` key.
///
/// `None` unless every alternative is a sealed shape whose values are int
/// or string literals, or a generic array whose values are valid keys,
/// which leaves the generic `array<TValue, TKey>` the stub declares.
pub(super) fn array_flip_type(args: &dyn ArrayFuncArgs) -> Option<PhpType> {
    let input = args.arg_raw_type(0)?;
    let flipped = input
        .union_members()
        .into_iter()
        .map(|member| flip_shape(member).or_else(|| flip_generic(member)))
        .collect::<Option<Vec<_>>>()?;
    Some(PhpType::union(flipped))
}

fn flip_generic(array: &PhpType) -> Option<PhpType> {
    let (key, non_empty) = match array.kind() {
        TypeKind::Generic(generic) => (
            array.iterable_key_type()?,
            is_non_empty_array_name(&generic.name),
        ),
        // `int[]` may have string keys too.
        TypeKind::Array(_) => (
            PhpType::union(vec![PhpType::int(), PhpType::string()]),
            false,
        ),
        _ => return None,
    };
    let value = normalize_array_key_type_keeping_literals(&array.iterable_element_type()?)?;
    Some(if non_empty {
        PhpType::generic("non-empty-array", vec![value, key])
    } else {
        PhpType::generic_array(value, key)
    })
}

fn flip_shape(shape: &PhpType) -> Option<PhpType> {
    let entries = explicit_key_shape_entries(shape)?;
    let ordered = !shape.has_unknown_key_order();
    let mut flipped: Vec<ShapeEntry> = Vec::with_capacity(entries.len());
    for entry in entries {
        let key = match entry.value_type.as_literal()? {
            literal @ LiteralValue::Int(_) => literal.parse_i64()?.to_string(),
            literal @ LiteralValue::String(_) => literal.exact_string_content()?.into_owned(),
            _ => return None,
        };
        // A value spelled like `Foo::BAR` would read back as a constant key.
        if is_opaque_shape_key(&key) || class_name_key(&key).is_some() {
            return None;
        }
        let flipped_value = shape_key_literal(entry.key.as_deref()?)?;
        // A repeated value keeps the last key that holds it, in the place
        // the first one took. When the entries' order is not known, or the
        // later entry may be missing, either key can be the one kept.
        if let Some(earlier) = flipped
            .iter_mut()
            .find(|e| e.key.as_deref() == Some(key.as_str()))
        {
            if ordered && !entry.optional {
                earlier.value_type = flipped_value;
                earlier.optional = false;
            } else {
                earlier.value_type =
                    PhpType::union(vec![earlier.value_type.clone(), flipped_value]);
                earlier.optional &= entry.optional;
            }
            continue;
        }
        flipped.push(ShapeEntry {
            value_type: flipped_value,
            key: Some(key),
            optional: entry.optional,
        });
    }
    Some(if ordered {
        PhpType::array_shape(flipped)
    } else {
        PhpType::unordered_array_shape(flipped)
    })
}
