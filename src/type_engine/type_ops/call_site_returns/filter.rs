//! `filter_var()`, `filter_input()` and their relatives: the filter and
//! flags a call passes decide the type it returns and the value it reports
//! a failure with. Mirrors PHPStan's `FilterFunctionReturnTypeHelper`.

use crate::atom::atom;
use crate::php_type::PhpType;

use super::super::conditional::ArgTypeResolver;
use super::{CallArgs, flatten_union, literal_int, split_bitwise_or};

/// `FILTER_DEFAULT` (also spelled `FILTER_UNSAFE_RAW`), the filter
/// `filter_var()` applies when none is given.
const FILTER_DEFAULT: i64 = 516;
const FILTER_VALIDATE_INT: i64 = 257;
const FILTER_VALIDATE_BOOL: i64 = 258;
const FILTER_VALIDATE_FLOAT: i64 = 259;
const FILTER_VALIDATE_REGEXP: i64 = 272;
const FILTER_VALIDATE_URL: i64 = 273;
const FILTER_VALIDATE_EMAIL: i64 = 274;
const FILTER_VALIDATE_IP: i64 = 275;
const FILTER_VALIDATE_MAC: i64 = 276;
const FILTER_VALIDATE_DOMAIN: i64 = 277;
const FILTER_REQUIRE_ARRAY: i64 = 16_777_216;
const FILTER_FORCE_ARRAY: i64 = 67_108_864;
pub(super) const FILTER_NULL_ON_FAILURE: i64 = 134_217_728;
const FILTER_THROW_ON_FAILURE: i64 = 268_435_456;

/// Every `FILTER_*` constant a filter or flags argument may name, so a call
/// written with the constants reads without a round trip through the
/// constant resolver.
const FILTER_CONSTANTS: &[(&str, i64)] = &[
    ("FILTER_FLAG_NONE", 0),
    ("FILTER_FLAG_ALLOW_OCTAL", 1),
    ("FILTER_FLAG_ALLOW_HEX", 2),
    ("FILTER_FLAG_STRIP_LOW", 4),
    ("FILTER_FLAG_STRIP_HIGH", 8),
    ("FILTER_FLAG_ENCODE_LOW", 16),
    ("FILTER_FLAG_ENCODE_HIGH", 32),
    ("FILTER_FLAG_ENCODE_AMP", 64),
    ("FILTER_FLAG_NO_ENCODE_QUOTES", 128),
    ("FILTER_FLAG_EMPTY_STRING_NULL", 256),
    ("FILTER_FLAG_STRIP_BACKTICK", 512),
    ("FILTER_FLAG_ALLOW_FRACTION", 4096),
    ("FILTER_FLAG_ALLOW_THOUSAND", 8192),
    ("FILTER_FLAG_ALLOW_SCIENTIFIC", 16384),
    ("FILTER_FLAG_SCHEME_REQUIRED", 65536),
    ("FILTER_FLAG_HOST_REQUIRED", 131_072),
    ("FILTER_FLAG_PATH_REQUIRED", 262_144),
    ("FILTER_FLAG_QUERY_REQUIRED", 524_288),
    ("FILTER_FLAG_IPV4", 1_048_576),
    ("FILTER_FLAG_IPV6", 2_097_152),
    ("FILTER_FLAG_HOSTNAME", 1_048_576),
    ("FILTER_FLAG_EMAIL_UNICODE", 1_048_576),
    ("FILTER_FLAG_NO_RES_RANGE", 4_194_304),
    ("FILTER_FLAG_NO_PRIV_RANGE", 8_388_608),
    ("FILTER_FLAG_GLOBAL_RANGE", 536_870_912),
    ("FILTER_REQUIRE_SCALAR", 33_554_432),
    ("FILTER_REQUIRE_ARRAY", FILTER_REQUIRE_ARRAY),
    ("FILTER_FORCE_ARRAY", FILTER_FORCE_ARRAY),
    ("FILTER_NULL_ON_FAILURE", FILTER_NULL_ON_FAILURE),
    ("FILTER_THROW_ON_FAILURE", FILTER_THROW_ON_FAILURE),
    ("FILTER_VALIDATE_INT", FILTER_VALIDATE_INT),
    ("FILTER_VALIDATE_BOOLEAN", FILTER_VALIDATE_BOOL),
    ("FILTER_VALIDATE_BOOL", FILTER_VALIDATE_BOOL),
    ("FILTER_VALIDATE_FLOAT", FILTER_VALIDATE_FLOAT),
    ("FILTER_VALIDATE_REGEXP", FILTER_VALIDATE_REGEXP),
    ("FILTER_VALIDATE_DOMAIN", FILTER_VALIDATE_DOMAIN),
    ("FILTER_VALIDATE_URL", FILTER_VALIDATE_URL),
    ("FILTER_VALIDATE_EMAIL", FILTER_VALIDATE_EMAIL),
    ("FILTER_VALIDATE_IP", FILTER_VALIDATE_IP),
    ("FILTER_VALIDATE_MAC", FILTER_VALIDATE_MAC),
    ("FILTER_DEFAULT", FILTER_DEFAULT),
    ("FILTER_UNSAFE_RAW", FILTER_DEFAULT),
    ("FILTER_SANITIZE_STRING", 513),
    ("FILTER_SANITIZE_STRIPPED", 513),
    ("FILTER_SANITIZE_ENCODED", 514),
    ("FILTER_SANITIZE_SPECIAL_CHARS", 515),
    ("FILTER_SANITIZE_EMAIL", 517),
    ("FILTER_SANITIZE_URL", 518),
    ("FILTER_SANITIZE_NUMBER_INT", 519),
    ("FILTER_SANITIZE_NUMBER_FLOAT", 520),
    ("FILTER_SANITIZE_MAGIC_QUOTES", 521),
    ("FILTER_SANITIZE_FULL_SPECIAL_CHARS", 522),
    ("FILTER_SANITIZE_ADD_SLASHES", 523),
    ("FILTER_CALLBACK", 1024),
];

/// The flags a filter call was given, and the options array (when it has
/// one), read from `options_param`.
///
/// The argument is either a bitmask of flags or an array with `flags` and
/// `options` keys. `None` when it is neither readable form.
pub(super) fn filter_flags(
    args: &CallArgs<'_>,
    options_param: &str,
) -> Option<(i64, Option<PhpType>)> {
    let Some(text) = args.text(options_param) else {
        return Some((0, None));
    };
    if let Some(mask) = mask_value(&text, args.resolver) {
        return Some((mask, None));
    }
    let resolved = args.resolve(&text)?;
    resolved.shape_entries()?;
    let flags = match resolved.shape_entry("flags") {
        Some(entry) if !entry.optional => literal_int(&entry.value_type)?,
        Some(_) => return None,
        None => 0,
    };
    let options = match resolved.shape_entry("options") {
        // An options entry that is not a readable shape could carry a
        // `default` that replaces the failure value; there is no telling
        // what the call returns then.
        Some(entry) if entry.value_type.shape_entries().is_some() && !entry.optional => {
            Some(entry.value_type.clone())
        }
        Some(_) => return None,
        None => None,
    };
    Some((flags, options))
}

/// What `filter_var()` returns for the filter and flags this call passes.
///
/// Mirrors PHPStan's `FilterFunctionReturnTypeHelper` minus the parts that
/// read the input value itself: the result is the type the filter produces,
/// plus the failure value (`false`, `null` under `FILTER_NULL_ON_FAILURE`,
/// or the `default` option) unless `FILTER_THROW_ON_FAILURE` turns failure
/// into an exception.
pub(super) fn filter_return(
    args: &CallArgs<'_>,
    filter_param: &str,
    options_param: &str,
) -> Option<PhpType> {
    let filter = match args.text(filter_param) {
        Some(text) => mask_value(&text, args.resolver)?,
        None => FILTER_DEFAULT,
    };
    let (flags, options) = filter_flags(args, options_param)?;
    if options.is_none()
        && let Some(known) = filter_known_input_return(args, filter, flags)
    {
        return Some(known);
    }
    let element = filter_scalar_return(filter, flags, options.as_ref())?;
    // Array input runs through the filter entry by entry, each failure
    // reported in its place. `FILTER_FORCE_ARRAY` wraps a scalar input in an
    // array, where `FILTER_REQUIRE_ARRAY` fails on one.
    if flags & FILTER_FORCE_ARRAY != 0 {
        return Some(PhpType::generic_array_val(element));
    }
    if flags & FILTER_REQUIRE_ARRAY != 0 {
        let array = PhpType::generic_array_val(element);
        if flags & FILTER_THROW_ON_FAILURE != 0 {
            return Some(array);
        }
        return Some(PhpType::union(vec![
            array,
            filter_failure(flags, options.as_ref()),
        ]));
    }
    Some(element)
}

/// `filter_var()` of an input whose type decides what the filter does with
/// it: an `int` passes `FILTER_VALIDATE_INT` unchanged, `'12'` becomes `12`,
/// `null` always fails, and so on, one union member at a time. Mirrors
/// PHPStan's `FilterFunctionReturnTypeHelper::determineExactType()`.
///
/// `None` when the call reads its input from elsewhere (`filter_input()`),
/// asks for an array, or any member of the input could go either way, which
/// leaves the result to what the filter alone decides.
fn filter_known_input_return(args: &CallArgs<'_>, filter: i64, flags: i64) -> Option<PhpType> {
    if flags & FILTER_REQUIRE_ARRAY != 0 {
        return None;
    }
    let input = args.resolve(&args.text("$value")?)?.strip_benevolence();
    let mut members = Vec::new();
    flatten_union(&input, &mut members);
    let mut values: Vec<PhpType> = Vec::new();
    let mut fails = false;
    for member in &members {
        match filter_exact_value(member, filter, flags)? {
            Some(value) => {
                if !values.contains(&value) {
                    values.push(value);
                }
            }
            None => fails = true,
        }
    }
    if fails && flags & FILTER_THROW_ON_FAILURE == 0 {
        values.push(filter_failure(flags, None));
    }
    if values.is_empty() {
        return None;
    }
    let result = PhpType::union(values);
    if flags & FILTER_FORCE_ARRAY != 0 {
        return Some(PhpType::generic_array_val(result));
    }
    Some(result)
}

/// `FILTER_FLAG_STRIP_*` and `FILTER_FLAG_ENCODE_*`: the flags under which
/// `FILTER_DEFAULT` rewrites a string rather than passing it through.
const FILTER_DEFAULT_REWRITE_FLAGS: i64 = 4 | 8 | 16 | 32 | 64 | 512;
const FILTER_FLAG_ALLOW_OCTAL: i64 = 1;
const FILTER_FLAG_ALLOW_HEX: i64 = 2;

/// What `filter` makes of a value of type `ty`: `Some(Some(value))` when it
/// passes as `value`, `Some(None)` when it always fails, and `None` when
/// the type does not decide.
fn filter_exact_value(ty: &PhpType, filter: i64, flags: i64) -> Option<Option<PhpType>> {
    let is_bool = ty.is_bool() || ty.is_true() || ty.is_false();
    match filter {
        FILTER_VALIDATE_BOOL => {
            if is_bool {
                return Some(Some(ty.clone()));
            }
            if ty.is_null() {
                return Some(None);
            }
        }
        FILTER_VALIDATE_FLOAT => {
            if ty.is_float_subtype() {
                return Some(Some(ty.clone()));
            }
            if let Some(value) = literal_int(ty) {
                return Some(Some(PhpType::literal_float(format!("{:?}", value as f64))));
            }
            if ty.is_int_subtype() {
                return Some(Some(PhpType::float()));
            }
            if ty.is_true() {
                return Some(Some(PhpType::literal_float("1.0")));
            }
            if ty.is_false() || ty.is_null() {
                return Some(None);
            }
        }
        FILTER_VALIDATE_INT => {
            if ty.is_int_subtype() {
                return Some(Some(ty.clone()));
            }
            if ty.is_true() {
                return Some(Some(PhpType::literal_int("1")));
            }
            if ty.is_false() || ty.is_null() {
                return Some(None);
            }
            let literal = ty.as_literal()?;
            if let Some(value) = literal.parse_f64() {
                let whole = value.fract() == 0.0 && value.abs() < i64::MAX as f64;
                return Some(whole.then(|| PhpType::literal_int((value as i64).to_string())));
            }
            let content = literal.string_content()?;
            if flags & (FILTER_FLAG_ALLOW_OCTAL | FILTER_FLAG_ALLOW_HEX) != 0 {
                return None;
            }
            // The filter trims the same characters `trim()` does by default.
            let content = content.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\0']);
            let digits = content.strip_prefix(['+', '-']).unwrap_or(content);
            let canonical = !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && (digits == "0" || !digits.starts_with('0'));
            return Some(
                canonical
                    .then(|| content.parse::<i64>().ok())
                    .flatten()
                    .map(|value| PhpType::literal_int(value.to_string())),
            );
        }
        FILTER_DEFAULT if flags & FILTER_DEFAULT_REWRITE_FLAGS == 0 && ty.is_string_subtype() => {
            return Some(Some(ty.clone()));
        }
        _ => {}
    }
    None
}

/// What a filter produces for one scalar: the filtered value, or the
/// failure value [`filter_failure`] names.
fn filter_scalar_return(filter: i64, flags: i64, options: Option<&PhpType>) -> Option<PhpType> {
    let mut filtered = match filter {
        FILTER_VALIDATE_INT => PhpType::int(),
        FILTER_VALIDATE_BOOL => PhpType::bool(),
        FILTER_VALIDATE_FLOAT => PhpType::float(),
        FILTER_VALIDATE_URL | FILTER_VALIDATE_EMAIL | FILTER_VALIDATE_IP | FILTER_VALIDATE_MAC => {
            PhpType::named(atom("non-falsy-string"))
        }
        FILTER_VALIDATE_REGEXP | FILTER_VALIDATE_DOMAIN | FILTER_DEFAULT | 513..=523 => {
            PhpType::string()
        }
        // `FILTER_CALLBACK` returns whatever the callback does, and an
        // unknown filter id is a warning that returns `false`.
        _ => return None,
    };

    let option = |key: &str| filter_option(options, key);
    if filter == FILTER_VALIDATE_INT {
        let min = option("min_range").as_ref().and_then(literal_int);
        let max = option("max_range").as_ref().and_then(literal_int);
        if min.is_some() || max.is_some() {
            filtered = PhpType::int_range(
                min.map_or_else(|| "min".to_string(), |v| v.to_string()),
                max.map_or_else(|| "max".to_string(), |v| v.to_string()),
            );
        }
    }

    if flags & FILTER_THROW_ON_FAILURE != 0 {
        return Some(filtered);
    }
    let failure = filter_failure(flags, options);
    // `bool|false` is just `bool`, and a `string` default is a string.
    if failure.is_subtype_of(&filtered) {
        return Some(filtered);
    }
    Some(PhpType::union(vec![filtered, failure]))
}

/// A required entry of the filter's `options` array.
fn filter_option(options: Option<&PhpType>, key: &str) -> Option<PhpType> {
    options
        .and_then(|o| o.shape_entry(key))
        .filter(|entry| !entry.optional)
        .map(|entry| entry.value_type.clone())
}

/// What a filter returns when the value fails it: the `default` option,
/// else `null` under `FILTER_NULL_ON_FAILURE` and `false` otherwise.
fn filter_failure(flags: i64, options: Option<&PhpType>) -> PhpType {
    filter_option(options, "default").unwrap_or_else(|| {
        if flags & FILTER_NULL_ON_FAILURE != 0 {
            PhpType::null()
        } else {
            PhpType::false_()
        }
    })
}

/// The integer value of a bitmask expression, or `None` when any of its
/// `|`-separated terms cannot be pinned down.
///
/// Each term is read as a known `FILTER_*` constant (with or without a
/// leading `\`), an integer literal, or through the resolved type of any
/// other expression when that is a literal integer.
fn mask_value(text: &str, arg_type_resolver: ArgTypeResolver<'_>) -> Option<i64> {
    split_bitwise_or(text)
        .into_iter()
        .try_fold(0_i64, |acc, term| {
            Some(acc | term_value(term, arg_type_resolver)?)
        })
}

fn term_value(term: &str, arg_type_resolver: ArgTypeResolver<'_>) -> Option<i64> {
    let term = term.trim();
    let bare = term.trim_start_matches('\\');
    if let Some(&(_, value)) = FILTER_CONSTANTS.iter().find(|(name, _)| *name == bare) {
        return Some(value);
    }
    crate::php_type::parse_php_int_literal(term).or_else(|| {
        arg_type_resolver
            .and_then(|resolve| resolve(term))
            .as_ref()
            .and_then(literal_int)
    })
}
