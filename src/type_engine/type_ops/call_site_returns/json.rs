//! `json_encode()`, whose flags decide whether it can return `false`, and
//! `json_decode()`, whose result a literal JSON argument decides.

use crate::atom::atom;
use crate::php_type::{PhpType, ShapeEntry};

use super::{CallArgs, JSON_THROW_ON_ERROR, bitmask_sets_flag, without_false};

pub(super) fn json_encode_return(args: &CallArgs<'_>, declared: &PhpType) -> Option<PhpType> {
    let flags = args.text("$flags")?;
    if !bitmask_sets_flag(
        &flags,
        "JSON_THROW_ON_ERROR",
        JSON_THROW_ON_ERROR,
        args.resolver,
    ) {
        return None;
    }
    without_false(declared)
}

/// `JSON_OBJECT_AS_ARRAY`, as defined by PHP's `ext/json/php_json.h`.
const JSON_OBJECT_AS_ARRAY: i64 = 1;

/// `json_decode()` of a literal JSON string (or a union of them): the value
/// it decodes to, with objects as `stdClass` or, when `$associative` is
/// `true` or left `null` under `JSON_OBJECT_AS_ARRAY`, as array shapes.
/// Text that is not valid JSON decodes to `null`. JSON that is not a known
/// literal, decoded with objects as arrays, can be anything but an object.
///
/// `None` when the decoding mode cannot be read, or when the JSON cannot be
/// read and objects may decode as `stdClass`.
pub(super) fn json_decode_return(args: &CallArgs<'_>) -> Option<PhpType> {
    let object_as_array = || {
        args.text("$flags").is_some_and(|flags| {
            bitmask_sets_flag(
                &flags,
                "JSON_OBJECT_AS_ARRAY",
                JSON_OBJECT_AS_ARRAY,
                args.resolver,
            )
        })
    };
    let associative = args.text("$associative");
    let modes: &[bool] = match associative.as_deref().map(str::trim) {
        None => &[false],
        Some(text) if text.eq_ignore_ascii_case("null") => {
            if object_as_array() {
                &[true]
            } else {
                &[false]
            }
        }
        Some(text) if text.eq_ignore_ascii_case("true") => &[true],
        Some(text) if text.eq_ignore_ascii_case("false") => &[false],
        Some(text) => {
            let ty = args.resolve(text)?;
            if ty.is_true() {
                &[true]
            } else if ty.is_false() {
                &[false]
            } else if ty.is_subtype_of(&PhpType::parse("bool|null")) {
                &[false, true]
            } else {
                return None;
            }
        }
    };
    let texts: Option<Vec<String>> = args
        .text("$json")
        .and_then(|text| args.resolve(&text))
        .and_then(|json| {
            json.union_members()
                .into_iter()
                .map(|member| Some(member.as_literal()?.string_content()?.into_owned()))
                .collect()
        });
    let Some(texts) = texts else {
        return (modes == [true]).then(|| PhpType::parse("array|bool|float|int|string|null"));
    };
    let mut results: Vec<PhpType> = Vec::new();
    for text in &texts {
        let decoded = serde_json::from_str::<JsonValue>(text).ok();
        for &assoc in modes {
            let ty = match &decoded {
                Some(value) => json_value_type(value, assoc, &mut 0)?,
                None => PhpType::null(),
            };
            if !results.contains(&ty) {
                results.push(ty);
            }
        }
    }
    Some(PhpType::union(results))
}

/// How many values a decoded document may hold before it is left typed as
/// the declared `mixed`: a literal that large is a data blob, not a value a
/// caller tells apart.
const MAX_JSON_VALUES: usize = 64;

/// A decoded JSON value, keeping an object's keys in the order they were
/// written (PHP does too) rather than sorted.
enum JsonValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl<'de> serde::Deserialize<'de> for JsonValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = JsonValue;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON value")
            }
            fn visit_unit<E>(self) -> Result<JsonValue, E> {
                Ok(JsonValue::Null)
            }
            fn visit_bool<E>(self, v: bool) -> Result<JsonValue, E> {
                Ok(JsonValue::Bool(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<JsonValue, E> {
                Ok(JsonValue::Int(v))
            }
            fn visit_u64<E>(self, v: u64) -> Result<JsonValue, E> {
                // PHP decodes an integer past `PHP_INT_MAX` as a float.
                Ok(i64::try_from(v).map_or(JsonValue::Float(v as f64), JsonValue::Int))
            }
            fn visit_f64<E>(self, v: f64) -> Result<JsonValue, E> {
                Ok(JsonValue::Float(v))
            }
            fn visit_str<E>(self, v: &str) -> Result<JsonValue, E> {
                Ok(JsonValue::String(v.to_string()))
            }
            fn visit_string<E>(self, v: String) -> Result<JsonValue, E> {
                Ok(JsonValue::String(v))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<JsonValue, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(JsonValue::Array(items))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<JsonValue, A::Error> {
                let mut entries: Vec<(String, JsonValue)> = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, JsonValue>()? {
                    // A repeated key keeps its first position and its last value.
                    match entries.iter_mut().find(|(k, _)| *k == key) {
                        Some(entry) => entry.1 = value,
                        None => entries.push((key, value)),
                    }
                }
                Ok(JsonValue::Object(entries))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// The PHP type `json_decode()` gives `value`, objects decoded as arrays
/// when `assoc`. `None` once `count` passes [`MAX_JSON_VALUES`].
fn json_value_type(value: &JsonValue, assoc: bool, count: &mut usize) -> Option<PhpType> {
    *count += 1;
    if *count > MAX_JSON_VALUES {
        return None;
    }
    Some(match value {
        JsonValue::Null => PhpType::null(),
        JsonValue::Bool(true) => PhpType::true_(),
        JsonValue::Bool(false) => PhpType::false_(),
        JsonValue::Int(v) => PhpType::literal_int(v.to_string()),
        JsonValue::Float(v) if v.is_finite() => PhpType::literal_float(format!("{v:?}")),
        JsonValue::Float(_) => PhpType::float(),
        JsonValue::String(v) => PhpType::literal_string_value(v),
        JsonValue::Array(items) => PhpType::array_shape(
            items
                .iter()
                .map(|item| {
                    Some(ShapeEntry {
                        key: None,
                        value_type: json_value_type(item, assoc, count)?,
                        optional: false,
                    })
                })
                .collect::<Option<_>>()?,
        ),
        JsonValue::Object(_) if !assoc => PhpType::named(atom("stdClass")),
        JsonValue::Object(entries) => PhpType::array_shape(
            entries
                .iter()
                .map(|(key, item)| {
                    let plain = crate::php_type::canonical_int_key(key).is_some()
                        || (key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                            && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
                    plain.then_some(())?;
                    Some(ShapeEntry {
                        key: Some(key.clone()),
                        value_type: json_value_type(item, assoc, count)?,
                        optional: false,
                    })
                })
                .collect::<Option<_>>()?,
        ),
    })
}
