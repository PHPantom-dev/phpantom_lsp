//! Keyword and builtin-type name classifiers.

/// A pattern matching PHPStan's refinements of `int`, lowercased.
macro_rules! int_refinement {
    () => {
        "positive-int" | "negative-int" | "non-positive-int" | "non-negative-int" | "non-zero-int"
    };
}
pub(crate) use int_refinement;

/// A pattern matching PHPStan's refinements of `string`, lowercased.
macro_rules! string_refinement {
    () => {
        "non-empty-string"
            | "numeric-string"
            | "class-string"
            | "interface-string"
            | "literal-string"
            | "callable-string"
            | "truthy-string"
            | "non-falsy-string"
            | "trait-string"
            | "enum-string"
            | "lowercase-string"
            | "uppercase-string"
            | "non-empty-lowercase-string"
            | "non-empty-uppercase-string"
            | "non-empty-literal-string"
    };
}
pub(crate) use string_refinement;

/// Whether a lowercased type name is a pseudo-type that only counts as one
/// when it is written in lowercase.
///
/// PHP's reserved type keywords are case-insensitive, so `FLOAT` is the scalar
/// and a class can never be named `Float`. The names here are different: none
/// of them is one of PHP's actual reserved type keywords (those are `int`,
/// `float`, `bool`, and `string`; PHP has no `resource` type-hint at all), so
/// a class can legally be named `Integer`, `Boolean`, `Double`, `Resource`,
/// `Number` (PHP 8.4's `BcMath\Number`), `Real`, `Scalar` (nikic/php-parser's
/// `PhpParser\Node\Scalar`), or `Numeric`. `integer`, `boolean`, and `double`
/// are only aliases `gettype()`/legacy PHPDoc use for `int`/`bool`/`float`;
/// `number` (`int|float`), `scalar` (`int|float|string|bool`) and `numeric`
/// (`int|float|numeric-string`) are PHPDoc-only pseudo-types; `real` was
/// removed from PHP in 8.0. Any casing other than all-lowercase is a class
/// reference and must not be folded into the scalar/alias.
pub(crate) fn is_lowercase_only_pseudo_type(lower: &str) -> bool {
    matches!(
        lower,
        "number" | "real" | "integer" | "boolean" | "double" | "resource" | "scalar" | "numeric"
    )
}

/// The pseudo-type a capitalised spelling of an
/// [`is_lowercase_only_pseudo_type`] name (`Number`, `BOOLEAN`) stands for,
/// in lowercase, or `None` for any other name.
///
/// Such a spelling is a class reference first. Only when no class answers
/// to it does PHPStan read it as the pseudo-type, and so do we.
pub(crate) fn capitalised_pseudo_type(name: &str) -> Option<&'static str> {
    if !name.bytes().any(|b| b.is_ascii_uppercase()) {
        return None;
    }
    with_ascii_lowercase(name, |lower| {
        Some(match lower {
            "number" => "number",
            "real" => "real",
            "integer" => "integer",
            "boolean" => "boolean",
            "double" => "double",
            "resource" => "resource",
            "scalar" => "scalar",
            "numeric" => "numeric",
            _ => return None,
        })
    })
}

/// Whether `name` (unqualified) is spelled the way PHPStan reads a
/// constant in a type position, `[A-Z_][A-Z0-9_]*`. A class may be spelled
/// so too (`PDO`), and a class of that name takes precedence.
pub(crate) fn is_constant_name_spelling(name: &str) -> bool {
    name.bytes()
        .next()
        .is_some_and(|b| b.is_ascii_uppercase() || b == b'_')
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && !is_keyword_type(name)
}

/// Lowercase `name` for keyword matching, leaving the casing of a
/// [`is_lowercase_only_pseudo_type`] name intact so a class of that name falls
/// through to the caller's class handling instead of matching the pseudo-type.
///
/// The lowercase copy lives on the stack, so a name too long to be a keyword
/// reaches `f` as the empty string.
pub(crate) fn with_keyword_lowercase<R>(name: &str, f: impl FnOnce(&str) -> R) -> R {
    with_ascii_lowercase(name, |lower| {
        if lower != name && is_lowercase_only_pseudo_type(lower) {
            f(name)
        } else {
            f(lower)
        }
    })
}

/// Whether `name` is a type PHP itself accepts in a native declaration.
///
/// This is PHP's own list, not the type vocabulary a docblock may draw on:
/// `resource`, `integer`, `number`, `list`, and every hyphenated PHPStan
/// spelling are missing from it deliberately. PHP reads an identifier it
/// does not recognise here as a class name ("`resource` is not a supported
/// builtin type and will be interpreted as a class name"), so anything
/// this returns `false` for is a class reference wherever a *native* type
/// is written, however well a docblock would understand it.
///
/// Native type names are reserved keywords, so they match in any casing.
pub(crate) fn is_native_type_name(name: &str) -> bool {
    with_ascii_lowercase(name, is_native_type_name_lower)
}

fn is_native_type_name_lower(lower: &str) -> bool {
    matches!(
        lower,
        "int"
            | "float"
            | "string"
            | "bool"
            | "array"
            | "object"
            | "callable"
            | "iterable"
            | "mixed"
            | "void"
            | "never"
            | "null"
            | "false"
            | "true"
            | "self"
            | "static"
            | "parent"
    )
}

/// Whether a type name is a keyword that should never be resolved as a
/// class name.
///
/// This is a superset of [`is_scalar_name`] that also includes PHPDoc-only
/// pseudo-types and special names that should never be treated as class
/// references.
pub(crate) fn is_keyword_type(name: &str) -> bool {
    if is_scalar_name(name) {
        return true;
    }
    with_ascii_lowercase(name, is_keyword_type_lower)
}

fn is_keyword_type_lower(lower: &str) -> bool {
    matches!(
        lower,
        // ── Integer refinements ─────────────────────────────────
        "non-zero-int"
            | "int-mask"
            | "int-mask-of"
            // ── String refinements ──────────────────────────────────
            | "literal-string"
            | "callable-string"
            | "uppercase-string"
            | "non-empty-uppercase-string"
            | "non-empty-literal-string"
            // The Laravel PHPStan extensions' name for a string that
            // names a Blade template.
            | "view-string"
            // ── Class-string variants ───────────────────────────────
            | "trait-string"
            | "enum-string"
            // ── Array / list refinements ────────────────────────────
            | "associative-array"
            // ── Scalar / mixed variants ─────────────────────────────
            | "mixed"
            | "empty-scalar"
            | "non-empty-scalar"
            | "non-empty-mixed"
            | "empty"
            // ── Object / callable variants ──────────────────────────
            | "callable-object"
            | "callable-array"
            // ── Resource variants ───────────────────────────────────
            | "closed-resource"
            | "open-resource"
            // ── Never aliases ───────────────────────────────────────
            | "no-return"
            | "noreturn"
            | "never-return"
            | "never-returns"
            // ── Key / value projection ──────────────────────────────
            | "key-of"
            | "value-of"
            // ── Special keywords ────────────────────────────────────
            | "class"
            // ── PHPStan lenient-union wrapper ───────────────────────
            | "__benevolent"
            // ── PHPStan recursive type and its self-reference ───────
            | "__recursive"
            | "__recursion"
            | "builder-of"
            | "collection-of"
            | "factory-of"
            | "relation-of"
    )
}

/// Whether `name` is a hyphenated PHPDoc pseudo-type spelling that no keyword
/// in [`is_keyword_type`] covers.
///
/// PHP identifiers cannot contain `-`, so such a name can never name a class:
/// it is a pseudo-type from some analyzer's vocabulary (`pure-callable`,
/// `literal-int`, `stringable-object`, …) that we have no model for. Resolving
/// it the way a class name is resolved qualifies it against the enclosing
/// namespace and then enforces a type no value can ever satisfy, so callers
/// degrade it to `mixed` instead.
///
/// The spellings [`unmodelled_refinement_base`] knows count in any casing.
/// Any other hyphenated name with an uppercase letter is a template name
/// (`@template T-all`, which PHPStan accepts), and only the declaring scope
/// knows that, so it is kept.
pub(crate) fn is_unmodelled_pseudo_type(name: &str) -> bool {
    name.contains('-')
        && !is_keyword_type(name)
        && (!name.bytes().any(|b| b.is_ascii_uppercase())
            || unmodelled_refinement_base(name).is_some())
}

/// Whether the type text `text` names a hyphenated pseudo-type that no
/// analyzer vocabulary we know of has (`foo-bar`, `foo-bar<Test>`), which
/// PHPStan reads as an error type rather than as anything a value could be.
///
/// Read from the text because parsing reads such a name as `mixed`.
/// Quoted strings and array shape keys (`array{foo-bar: int}`) are not
/// type names.
pub(crate) fn names_unknown_pseudo_type(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' || b == b'"' {
            i += 1;
            while i < bytes.len() && bytes[i] != b {
                i += 1;
            }
            i += 1;
            continue;
        }
        if !(b.is_ascii_alphabetic() || b == b'_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-' | b'\\'))
        {
            i += 1;
        }
        let name = &text[start..i];
        let rest = text[i..].trim_start();
        let is_shape_key =
            rest.starts_with(':') && !rest.starts_with("::") || rest.starts_with("?:");
        if !is_shape_key
            && is_unmodelled_pseudo_type(name)
            && unmodelled_refinement_base(name).is_none()
        {
            return true;
        }
    }
    false
}

/// The type a PHPDoc refinement we have no model for widens to.
///
/// These spellings are recognized (the PHPDoc grammar has a keyword for each),
/// but the property each one adds — that an int is known at analysis time, that
/// a callable has no side effects, that an object has `__toString` — is not one
/// we can decide.  What we can decide is the type being refined, and every
/// value satisfying the refinement satisfies that, so widening keeps all the
/// accuracy available without enforcing a constraint we cannot check.
///
/// Matched in any casing, as PHPStan does (`pure-Closure`): a class name
/// cannot contain `-`, so no spelling of these is a class reference.
pub(crate) fn unmodelled_refinement_base(name: &str) -> Option<&'static str> {
    with_ascii_lowercase(name, unmodelled_refinement_base_lower)
}

fn unmodelled_refinement_base_lower(lower: &str) -> Option<&'static str> {
    Some(match lower {
        "literal-int" => "int",
        "literal-float" => "float",
        "decimal-int-string" => "numeric-string",
        "non-decimal-int-string" => "string",
        "lowercase-callable-string" | "uppercase-callable-string" => "callable-string",
        "stringable-object" => "object",
        "pure-callable" => "callable",
        // Fully qualified: `Closure` is a class, and a bare one would be
        // resolved against the docblock's own namespace.
        "pure-closure" | "static-closure" | "static-pure-closure" => "\\Closure",
        "class-string-map" => "array",
        _ => return None,
    })
}

/// Whether a type name is a primitive scalar / built-in type: `int`,
/// `float`, `string`, `bool`, `void`, `never`, `null`, `false`, `true`,
/// `array`, `callable`, `iterable`, `resource` (and PHP aliases).
///
/// Unlike [`is_scalar_name`], this excludes `mixed`, `object`, `self`,
/// `static`, `parent`, `class-string`, and other PHPDoc pseudo-types.
pub(crate) fn is_primitive_scalar_name(name: &str) -> bool {
    with_keyword_lowercase(name, |lower| {
        matches!(
            lower,
            "int"
                | "integer"
                | "float"
                | "double"
                | "real"
                | "string"
                | "bool"
                | "boolean"
                | "void"
                | "never"
                | "null"
                | "false"
                | "true"
                | "array"
                | "callable"
                | "iterable"
                | "resource"
        )
    })
}

/// Whether a type name is a PHPDoc refinement or union of the types in
/// [`is_primitive_scalar_name`], none of which can hold an object.
pub(crate) fn is_refined_scalar_name(name: &str) -> bool {
    with_keyword_lowercase(name, |lower| {
        matches!(
            lower,
            int_refinement!()
                | string_refinement!()
                | "int-mask"
                | "int-mask-of"
                | "model-property"
                | "view-string"
                | "array-key"
                | "scalar"
                | "numeric"
                | "number"
                | "list"
                | "non-empty-list"
                | "non-empty-array"
                | "associative-array"
                | "callable-array"
                | "open-resource"
                | "closed-resource"
        )
    })
}

/// Returns `true` when `name` is a built-in type keyword (case-sensitive) that
/// can never be a class name.  Covers PHP scalar/pseudo types and PHPStan
/// refinement types.
///
/// Only matches exact lowercase forms.  PHP allows classes named `Resource`,
/// `String`, `Object`, etc. (capitalised), so a case-insensitive check would
/// produce false positives.
///
/// Used by class resolution to short-circuit lookups for namespace-qualified
/// type hints like `Tests\Feature\int`, and by type resolution to skip class
/// loading for names that are obviously not classes.
pub(crate) fn is_builtin_non_class_type(name: &str) -> bool {
    matches!(
        name,
        "int"
            | "float"
            | "string"
            | "bool"
            | "array"
            | "object"
            | "null"
            | "void"
            | "never"
            | "mixed"
            | "true"
            | "false"
            | "callable"
            | "iterable"
            | "resource"
            | "numeric"
            | "scalar"
            | int_refinement!()
            | string_refinement!()
            | "model-property"
            | "array-key"
            | "list"
            | "non-empty-list"
            | "non-empty-array"
            | "empty"
            | "no-return"
            | "never-return"
            | "never-returns"
            | "number"
            | "double"
            | "boolean"
            | "integer"
            | "real"
    )
}

/// Whether `name` is one of `keywords`, in any casing.  Compares lengths
/// before anything else, so a name that is none of them costs next to
/// nothing.
#[inline]
pub(super) fn is_one_of(name: &str, keywords: &[&str]) -> bool {
    keywords
        .iter()
        .any(|keyword| name.eq_ignore_ascii_case(keyword))
}

/// Returns `true` for type names that represent array-like types in PHP.
pub fn is_array_like_name(name: &str) -> bool {
    is_one_of(
        name,
        &[
            "array",
            "list",
            "non-empty-array",
            "non-empty-list",
            "iterable",
        ],
    )
}

/// Returns `true` for array-like type names that promise at least one
/// element.
pub fn is_non_empty_array_name(name: &str) -> bool {
    is_one_of(name, &["non-empty-array", "non-empty-list"])
}

/// Returns `true` for array-like type names that guarantee sequential
/// integer keys starting at zero.
pub fn is_list_name(name: &str) -> bool {
    is_one_of(name, &["list", "non-empty-list"])
}

/// Public wrapper around [`is_scalar_name`] for use by other modules
/// (e.g. type-guard narrowing in `narrowing.rs`).
pub fn is_scalar_name_pub(name: &str) -> bool {
    is_scalar_name(name)
}

pub(crate) fn is_scalar_name(name: &str) -> bool {
    // `number` is a PHPDoc-only pseudo-type (int|float) and only in its exact
    // lowercase spelling. PHP has no native `number` type and allows a class
    // named `Number` (e.g. PHP 8.4's `BcMath\Number`), so any other casing is
    // a real class reference and must not be classified as a scalar.
    if name == "number" {
        return true;
    }
    with_ascii_lowercase(name, |lower| is_scalar_name_lower(name, lower))
}

/// Run `f` on an ASCII-lowercased copy of `name` held in a stack buffer.
///
/// A name longer than every keyword cannot match one, so `f` gets a
/// string no keyword equals instead of the name's lowercase.
fn with_ascii_lowercase<R>(name: &str, f: impl FnOnce(&str) -> R) -> R {
    const CAP: usize = 48;
    let bytes = name.as_bytes();
    if bytes.len() > CAP {
        return f("");
    }
    let mut buf = [0u8; CAP];
    for (dst, src) in buf.iter_mut().zip(bytes) {
        *dst = src.to_ascii_lowercase();
    }
    // Lowercasing ASCII bytes of valid UTF-8 keeps it valid.
    f(std::str::from_utf8(&buf[..bytes.len()]).unwrap_or(""))
}

fn is_scalar_name_lower(name: &str, lower: &str) -> bool {
    // `integer`, `boolean`, `double`, `resource`, `scalar`, and `numeric` are
    // PHP aliases/pseudo-types, not reserved keywords (see
    // `is_lowercase_only_pseudo_type`), so a project may legally declare a
    // class of one of these names — `PhpParser\Node\Scalar` is one such class.
    // Only the exact lowercase spelling counts as the alias.
    if matches!(
        lower,
        "integer" | "boolean" | "double" | "resource" | "scalar" | "numeric"
    ) {
        return name == lower;
    }
    matches!(
        lower,
        "int"
            | "float"
            | "string"
            | "bool"
            | "void"
            | "never"
            | "null"
            | "false"
            | "true"
            | "array"
            | "callable"
            | "iterable"
            | "object"
            | "self"
            | "static"
            | "parent"
            | "$this"
            | string_refinement!()
            | "model-property"
            | "view-string"
            | "array-key"
            | "scalar"
            | "numeric"
            | int_refinement!()
            | "non-empty-array"
            | "non-empty-list"
            | "list"
            | "associative-array"
            | "callable-array"
            | "callable-object"
            | "open-resource"
            | "closed-resource"
    )
}

/// Returns `true` for names that look like user-defined class,
/// interface, or enum names (as opposed to scalar types, keywords,
/// or pseudo-types).
///
/// This is used as a positive-space guard in the `"object"` subtype
/// arm of [`is_named_subtype`]: only names that pass this check are
/// treated as class-like (and therefore subtypes of `object`).
///
/// Names in [`is_scalar_name`] are excluded (not class-like).  Any
/// remaining identifier that starts with a letter or `_` is assumed
/// to be a class name.  This means unknown pseudo-types that are NOT
/// in `is_scalar_name` fail **open** (treated as class-like).  When
/// new PHPStan pseudo-types are introduced, they must be added to
/// `is_scalar_name` to avoid being misclassified as class names.
pub(crate) fn is_class_like_name(name: &str) -> bool {
    // FQN with namespace separator — definitely a class.
    if name.contains('\\') {
        return true;
    }
    // Known scalar/keyword/pseudo-types are not class-like.
    if is_scalar_name(name) {
        return false;
    }
    // After filtering out all known scalars, keywords, and pseudo-types,
    // any remaining name that starts with a valid PHP identifier character
    // is treated as a class name. PHP allows lowercase class names
    // (e.g. finfo, simplexmlelement), so we don't require uppercase.
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

/// Normalize keyword type casing and PHP aliases to their canonical forms.
///
/// Unlike [`native_scalar_name`], this does **not** collapse PHPStan
/// refinement types (`non-empty-string`, `positive-int`, etc.) to their
/// base PHP types.  It only handles:
///
/// - PHP aliases: `integer` → `int`, `boolean` → `bool`, `double`/`real` → `float`
/// - Case normalization: `NULL` → `null`, `TRUE` → `true`, `aRray` → `array`
///
/// Class names and unrecognised identifiers pass through unchanged.
pub(crate) fn normalize_keyword_casing(name: &str) -> String {
    with_keyword_lowercase(name, |lower| match lower {
        // PHP aliases that map to a different canonical name.
        "integer" => "int".to_string(),
        "boolean" => "bool".to_string(),
        "double" | "real" => "float".to_string(),
        "no-return" | "noreturn" | "never-return" | "never-returns" => "never".to_string(),
        // Known keywords — return the lowercased form.
        "int" | "float" | "string" | "bool" | "void" | "never" | "null" | "false" | "true"
        | "mixed" | "object" | "array" | "callable" | "iterable" | "resource" | "self"
        | "static" | "parent"
        // PHPStan refinement types — lowercase but do NOT collapse.
        | int_refinement!() | string_refinement!()
        | "non-empty-array" | "non-empty-list" | "non-empty-mixed" | "associative-array"
        | "closed-resource" | "open-resource" | "callable-object" | "callable-array"
        | "stringable-object"
        | "array-key" | "scalar" | "numeric" => lower.to_string(),
        // `number`, `real`, `integer`, `boolean`, `double`, and `resource`
        // are aliases/pseudo-types only in lowercase; fall through so a
        // same-named class keeps its casing and the lowercase spellings
        // stay as-is.
        _ => name.to_string(),
    })
}

/// Map a PHPStan/docblock type name to its native PHP equivalent.
///
/// Returns `Some("int")` for `positive-int`, `Some("string")` for
/// `class-string`, `Some("array")` for `list`, etc.  Returns `None`
/// for names that have no single native PHP type (`scalar`, `numeric`,
/// `array-key`, `number`).  Class names pass through unchanged.
pub(crate) fn native_scalar_name(name: &str) -> Option<&str> {
    with_keyword_lowercase(name, |lower| match lower {
        // Direct native types.
        "int" | "integer" => Some("int"),
        "float" | "double" | "real" => Some("float"),
        "string" => Some("string"),
        "bool" | "boolean" => Some("bool"),
        "void" => Some("void"),
        "never" | "no-return" | "noreturn" | "never-return" | "never-returns" => Some("never"),
        "null" => Some("null"),
        "false" => Some("false"),
        "true" => Some("true"),
        "array" | "non-empty-array" | "list" | "non-empty-list" | "associative-array" => {
            Some("array")
        }
        "callable" | "callable-object" | "callable-array" => Some("callable"),
        "iterable" => Some("iterable"),
        "resource" | "closed-resource" | "open-resource" => Some("resource"),
        "mixed" | "non-empty-mixed" => Some("mixed"),
        "object" => Some("object"),
        "self" => Some("self"),
        "static" | "$this" => Some("static"),
        "parent" => Some("parent"),

        // PHPStan int refinements → int.
        int_refinement!() => Some("int"),

        // PHPStan string refinements → string.
        string_refinement!() => Some("string"),

        // Types with no single native equivalent.
        "scalar" | "numeric" | "array-key" | "empty-scalar" | "non-empty-scalar" | "empty" => None,

        // `number` (int|float) has no single native equivalent, but only in
        // its lowercase pseudo-type spelling; a `Number` class passes through.
        "number" if name == "number" => None,

        // Anything else is a class name — pass it through.
        _ => Some(name),
    })
}

/// What a byte can be in a class name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NameByte {
    /// Any part of a name segment, its first byte included.
    Start,
    /// Any part of a name segment but its first byte.
    Digit,
    Separator,
    Other,
}

/// Every class loaded by name asks [`is_plain_class_name`] about it, so its
/// bytes are looked up rather than tested against each range in turn.
static NAME_BYTES: [NameByte; 256] = {
    let mut table = [NameByte::Other; 256];
    let mut b = 0;
    while b < 256 {
        table[b] = match b as u8 {
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | 0x80.. => NameByte::Start,
            b'0'..=b'9' => NameByte::Digit,
            b'\\' => NameByte::Separator,
            _ => NameByte::Other,
        };
        b += 1;
    }
    table
};

/// Whether `name` is a single identifier-like word the PHPDoc parser reads
/// as a plain class reference: identifier characters and namespace
/// separators only, no keyword in any casing.
///
/// Anything this returns `false` for may still be a class name; it only
/// means the caller must run the full parser to find out.
pub(crate) fn is_plain_class_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let Some(&first) = bytes.first() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_' || first >= 0x80) || bytes.ends_with(b"\\") {
        return false;
    }
    let mut prev_sep = false;
    let mut namespaced = false;
    for &b in bytes {
        let kind = NAME_BYTES[b as usize];
        // A segment is not empty and does not start with a digit.
        if kind == NameByte::Other || (prev_sep && kind != NameByte::Start) {
            return false;
        }
        prev_sep = kind == NameByte::Separator;
        namespaced |= prev_sep;
    }
    // No keyword holds a `\`.
    if namespaced {
        return true;
    }
    with_ascii_lowercase(name, |lower| {
        !is_keyword_type_lower(lower)
            && !is_scalar_name_lower(name, lower)
            && !is_native_type_name_lower(lower)
            && !is_lowercase_only_pseudo_type(lower)
            && !matches!(
                lower,
                "list" | "key" | "min" | "max" | "new" | "global" | "const" | "readonly"
            )
    })
}

/// The keywords that can open a callable signature, lowercased.
pub(crate) const CALLABLE_KEYWORDS: &[&str] = &[
    "callable",
    "closure",
    "pure-callable",
    "pure-closure",
    "static-closure",
    "static-pure-closure",
];
