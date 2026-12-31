//! Parsing, AST conversion, and type-operator evaluation.

use std::collections::HashMap;

use mago_span::HasSpan;

use super::*;

impl PhpType {
    /// Parse a PHP type string into a structured [`PhpType`].
    ///
    /// This never fails. If the input cannot be parsed by
    /// `mago_phpdoc_syntax`, returns `PhpType::raw(input)`.
    ///
    /// PHPStan variance annotations (`covariant`, `contravariant`)
    /// inside generic parameter positions are parsed and discarded, so
    /// types like `BelongsTo<Category, covariant $this>` become
    /// `Generic("BelongsTo", [Named("Category"), Named("$this")])`.
    pub fn parse(input: &str) -> PhpType {
        Self::try_parse(input).unwrap_or_else(|| PhpType::raw(input))
    }

    /// Like [`PhpType::parse`], but returns `None` when `input` is not a
    /// valid type instead of keeping it as raw text.
    pub fn try_parse(input: &str) -> Option<PhpType> {
        if input.is_empty() {
            return Some(PhpType::untyped());
        }

        if super::keywords::is_plain_class_name(input) {
            return Some(PhpType::named(atom(input)));
        }

        // `static(Foo)` / `$this(Foo)` is how a bounded late-static type is
        // displayed, and no PHPDoc grammar covers it, so each one is smuggled
        // past the parser as a placeholder name and put back afterwards.
        if input.contains('(')
            && let Some((cleaned, bounds)) = replace_late_static_bounds(input)
        {
            return Some(parse_type_text(&cleaned)?.substitute(&bounds));
        }

        parse_type_text(input)
    }
}

fn parse_type_text(input: &str) -> Option<PhpType> {
    // Replace known hyphenated pseudo-types (e.g. `model-property`)
    // with underscore placeholders so Mago can parse the surrounding
    // type structure.  The placeholders are restored in the result.
    let postfixed = postfix_prefix_variadics(input);
    // `func_num_args()` is a conditional subject Psalm accepts and the
    // PHPDoc grammar does not, so it goes through as a plain name.
    let postfixed = if postfixed.contains(FUNC_NUM_ARGS_SUBJECT) {
        std::borrow::Cow::Owned(postfixed.replace(FUNC_NUM_ARGS_SUBJECT, FUNC_NUM_ARGS_PLACEHOLDER))
    } else {
        postfixed
    };
    let cleaned = replace_hyphenated_keywords(&postfixed);
    let lifted = extract_callable_templates(&cleaned);
    let (effective, callable_templates): (&str, &[_]) = match &lifted {
        Some((text, templates)) => (text, templates),
        None => (&cleaned, &[]),
    };

    let span = Span::new(
        FileId::zero(),
        Position::new(0),
        Position::new(effective.len() as u32),
    );

    let arena = LocalArena::new();
    match mago_phpdoc_syntax::parse_type(&arena, effective.as_bytes(), span) {
        Ok(ty) => {
            let src = Src {
                text: effective,
                callable_templates,
            };
            let converted = convert(&src, &ty);
            // Restoring walks and rebuilds the whole type, so it is left out
            // for the many types that hold no placeholder.
            Some(match cleaned {
                std::borrow::Cow::Borrowed(_) => converted,
                std::borrow::Cow::Owned(_) => restore_hyphenated_keywords(converted),
            })
        }
        Err(_) => try_parse_hyphenated_generic(input),
    }
}

/// The conditional subject that counts the arguments a call passed
/// (`(func_num_args() is 0 ? false : string)`).
pub(crate) const FUNC_NUM_ARGS_SUBJECT: &str = "func_num_args()";

/// The name [`FUNC_NUM_ARGS_SUBJECT`] is written as while the PHPDoc parser
/// runs.
const FUNC_NUM_ARGS_PLACEHOLDER: &str = "__phpantom_func_num_args";

/// Placeholder stem standing in for a bounded late-static type while the
/// PHPDoc parser runs.  Each occurrence gets its own index so several bounds
/// in one type stay distinct.
const LATE_STATIC_PLACEHOLDER: &str = "__phpantom_late_static_";

/// Rewrite every `static(Some\Class)` / `$this(Some\Class)` in `input` as a
/// placeholder name the PHPDoc grammar accepts, returning the rewritten text
/// alongside the substitutions that turn the placeholders back into bounded
/// late-static types.
///
/// That notation is the only spelling those types have and no grammar covers
/// it, so without the detour the bound is dropped and an unresolved `static`
/// keyword comes back out of a value whose class was known.  Rewriting in
/// place rather than matching the whole input means a bound nested in a
/// generic argument (`list<static(App\Foo)>`, which `replace_self_bound`
/// produces) survives the round trip too.
///
/// The bound must be a single class, with or without type arguments
/// (`static(Foo<T, static(Bar)>)`): `static(int)` and `static(Foo|Bar)` are
/// not shapes the display form ever produces, so they are left for the
/// ordinary parser rather than being invented here.  Returns `None` when the
/// input holds no such notation, which is the common case for a type that
/// merely contains a `callable(…)` shape.
fn replace_late_static_bounds(input: &str) -> Option<(String, HashMap<String, PhpType>)> {
    let mut bounds: HashMap<String, PhpType> = HashMap::new();
    let mut out = String::new();
    let mut cursor = 0;

    while let Some(open) = input[cursor..].find('(').map(|i| cursor + i) {
        let keyword = late_static_keyword(&input[..open]).filter(|&(start, _)| start >= cursor);
        let close = keyword.and_then(|_| matching_paren(input, open));
        let bound = close.and_then(|close| late_static_bound(input[open + 1..close].trim()));

        let (Some((start, is_this)), Some(close), Some(bound)) = (keyword, close, bound) else {
            out.push_str(&input[cursor..=open]);
            cursor = open + 1;
            continue;
        };

        out.push_str(&input[cursor..start]);
        let placeholder = format!("{LATE_STATIC_PLACEHOLDER}{}__", bounds.len());
        out.push_str(&placeholder);
        bounds.insert(
            placeholder,
            if is_this {
                PhpType::this_of(&bound)
            } else {
                PhpType::static_of(&bound)
            },
        );
        cursor = close + 1;
    }

    if bounds.is_empty() {
        return None;
    }
    out.push_str(&input[cursor..]);
    Some((out, bounds))
}

/// The index of the `)` that closes the `(` at `open`.
fn matching_paren(input: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in input[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The class a late-bound `static(…)` / `$this(…)` names between its
/// parentheses: a class name, or a class with type arguments.
fn late_static_bound(text: &str) -> Option<PhpType> {
    let is_name_char = |c: char| c.is_alphanumeric() || c == '_' || c == '\\';
    let name_end = text.find(|c: char| !is_name_char(c)).unwrap_or(text.len());
    let name = &text[..name_end];
    if name.is_empty() || is_keyword_type(name) {
        return None;
    }
    if name_end == text.len() {
        return Some(PhpType::named(atom(name)));
    }
    if !text.ends_with('>') || !text[name_end..].starts_with('<') {
        return None;
    }
    PhpType::try_parse(text).filter(|ty| matches!(ty.kind(), TypeKind::Generic(_)))
}

/// If `head` ends with a bare `static` or `$this` keyword, report where that
/// keyword starts and whether it was `$this`.
fn late_static_keyword(head: &str) -> Option<(usize, bool)> {
    for (keyword, is_this) in [("static", false), ("$this", true)] {
        let Some(start) = head.len().checked_sub(keyword.len()) else {
            continue;
        };
        if !head.is_char_boundary(start) || &head[start..] != keyword {
            continue;
        }
        let runs_on_from_a_name = head[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '\\' | '$' | '-'));
        if !runs_on_from_a_name {
            return Some((start, is_this));
        }
    }
    None
}

pub(crate) fn literal_number_type(raw: String) -> PhpType {
    if parse_php_int_literal(&raw).is_some() {
        PhpType::literal_int(raw)
    } else {
        PhpType::literal_float(raw)
    }
}

pub(crate) fn parse_php_int_literal(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (negative, body) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (false, rest)
    } else {
        (false, trimmed)
    };

    let clean = body.replace('_', "");
    let (radix, digits) = if let Some(rest) = clean
        .strip_prefix("0x")
        .or_else(|| clean.strip_prefix("0X"))
    {
        (16, rest)
    } else if let Some(rest) = clean
        .strip_prefix("0b")
        .or_else(|| clean.strip_prefix("0B"))
    {
        (2, rest)
    } else if let Some(rest) = clean
        .strip_prefix("0o")
        .or_else(|| clean.strip_prefix("0O"))
    {
        (8, rest)
    } else if clean.len() > 1
        && clean.starts_with('0')
        && clean.bytes().all(|b| (b'0'..=b'7').contains(&b))
    {
        (8, &clean[1..])
    } else {
        (10, clean.as_str())
    };

    if !digits.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }

    // The magnitude is read unsigned so `-9223372036854775808`, whose
    // magnitude is one past `i64::MAX`, still reads as `i64::MIN`.
    let magnitude = i128::from(u64::from_str_radix(digits, radix).ok()?);
    i64::try_from(if negative { -magnitude } else { magnitude }).ok()
}

pub(crate) fn parse_php_float_literal(raw: &str) -> Option<f64> {
    let clean = raw.trim().replace('_', "");
    if clean.is_empty() {
        return None;
    }
    clean.parse::<f64>().ok()
}

/// Hyphenated PHPDoc pseudo-type names that `mago_phpdoc_syntax` cannot
/// parse because hyphens are not valid PHP identifier characters.
/// Each pair is `(hyphenated, placeholder)`.
const HYPHENATED_KEYWORDS: &[(&str, &str)] = &[
    ("model-property", "__model_property__"),
    ("builder-of", "__builder_of__"),
    ("collection-of", "__collection_of__"),
    ("factory-of", "__factory_of__"),
    ("relation-of", "__relation_of__"),
];

/// Replace known hyphenated pseudo-type names with underscore
/// placeholders so that `mago_phpdoc_syntax` can parse the surrounding
/// type structure (e.g. `array<model-property<T>, mixed>`).
/// Rewrite Psalm's prefix variadic callable parameter (`callable(...mixed):
/// T`) as the postfix form the PHPDoc grammar accepts (`callable(mixed...):
/// T`).
///
/// Only an ellipsis that opens a parameter directly inside `(…)` is moved,
/// so an unsealed shape's `array{a: int, ...}` is left alone. A parameter
/// name after the type (`...mixed $args`) is dropped, as the parsed type
/// does not keep it anyway.
fn postfix_prefix_variadics(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains("...") {
        return std::borrow::Cow::Borrowed(s);
    }
    let bytes = s.as_bytes();
    let mut out = String::new();
    let mut copied = 0;
    let mut openers: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'(' | b'<' | b'{' | b'[' => openers.push(b),
            b')' | b'>' | b'}' | b']' => {
                openers.pop();
            }
            _ => {}
        }
        let opens_param = matches!(b, b'(' | b',') && openers.last() == Some(&b'(');
        if opens_param {
            let after = &s[i + 1..];
            let rest = after.trim_start();
            if let Some(ty_start) = rest.strip_prefix("...")
                && let ty_start = ty_start.trim_start()
                && ty_start
                    .bytes()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'\\' | b'?' | b'_'))
            {
                let ty_len = param_type_len(ty_start);
                out.push_str(&s[copied..=i]);
                out.push_str(ty_start[..ty_len].trim_end());
                out.push_str("...");
                // Skip the parameter name, if any, up to the separator.
                let tail = &ty_start[ty_len..];
                let name_len = tail.find([',', ')']).unwrap_or(tail.len());
                i = s.len() - tail.len() + name_len;
                copied = i;
                continue;
            }
        }
        i += 1;
    }
    if copied == 0 {
        return std::borrow::Cow::Borrowed(s);
    }
    out.push_str(&s[copied..]);
    std::borrow::Cow::Owned(out)
}

/// Length of the type at the start of a callable parameter: everything up
/// to the first top-level `,`, `)`, `=` or `$`.
fn param_type_len(s: &str) -> usize {
    let mut depth = 0usize;
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'(' | b'<' | b'{' | b'[' => depth += 1,
            b')' | b'>' | b'}' | b']' if depth > 0 => depth -= 1,
            b',' | b')' | b'=' | b'$' if depth == 0 => return i,
            _ => {}
        }
    }
    s.len()
}

fn replace_hyphenated_keywords(s: &str) -> std::borrow::Cow<'_, str> {
    let mut result = std::borrow::Cow::Borrowed(s);
    if !s.contains('-') {
        return result;
    }
    for &(hyphenated, placeholder) in HYPHENATED_KEYWORDS {
        if result.contains(hyphenated) {
            result = std::borrow::Cow::Owned(result.replace(hyphenated, placeholder));
        }
    }
    result
}

/// Restore hyphenated pseudo-type names from underscore placeholders
/// in a parsed `PhpType` tree.
fn restore_hyphenated_keywords(ty: PhpType) -> PhpType {
    ty.resolve_names(&|name| {
        let mut result = name.to_string();
        for &(hyphenated, placeholder) in HYPHENATED_KEYWORDS {
            if result.contains(placeholder) {
                result = result.replace(placeholder, hyphenated);
            }
        }
        result
    })
}

/// Try to parse a hyphenated PHPDoc pseudo-type with generic arguments
/// that `mago_phpdoc_syntax` does not recognise (e.g. `model-property<T>`).
///
/// Hyphens are not valid PHP identifier characters, so the Mago parser
/// rejects them.  Known pseudo-types like `class-string` and
/// `non-empty-string` have dedicated CST nodes, but the ones the Laravel
/// PHPStan extensions add, like `model-property`, do not.  This function
/// acts as a fallback when
/// the Mago parse fails: it splits the input at the first `<` that
/// follows a hyphenated base name, parses the inner type(s) recursively,
/// and returns `TypeKind::Generic` if the base name is a recognised
/// keyword type.
fn try_parse_hyphenated_generic(input: &str) -> Option<PhpType> {
    let angle = input.find('<')?;
    let base = &input[..angle];
    if !base.contains('-') || !super::keywords::is_keyword_type(base) {
        return None;
    }
    let inner = input.get(angle + 1..input.len().checked_sub(1)?)?;
    if !input.ends_with('>') {
        return None;
    }
    let args: Vec<PhpType> = inner.split(',').map(|s| PhpType::parse(s.trim())).collect();
    Some(PhpType::generic(base, args))
}

/// The written name of a class-like reference.
///
/// `mago-phpdoc-syntax` distinguishes the relative keywords (`self`,
/// `static`, `parent`) from ordinary identifiers, but every consumer here
/// resolves them later against the enclosing class, so both forms collapse
/// to the source text.
pub(crate) fn reference_kind_name<'a>(kind: &cst::ReferenceKind<'a>) -> &'a str {
    match kind {
        cst::ReferenceKind::Identifier(identifier) => bytes_to_str(identifier.value),
        cst::ReferenceKind::Self_(keyword)
        | cst::ReferenceKind::Static(keyword)
        | cst::ReferenceKind::Parent(keyword) => bytes_to_str(keyword.value),
    }
}

/// The runtime array key a shape field names, decoded from `src`.
///
/// A quoted key is written in source spelling, and the parser hands back
/// only the text between the quotes: `array{'a\b': int}` and
/// `array{"a\\b": int}` both arrive as `a\b` even though the first keys on
/// `a\b` and the second on `a\b` for different reasons, and `array{"\x38":
/// int}` arrives as `\x38` where PHP keys on the integer `8`. Decoding the
/// literal the way PHP decodes it is what lets a later reader ask whether
/// the key is an integer one. Every other spelling (a bare identifier, an
/// integer, a class constant) already is the value it names.
fn shape_key_text(src: &Src<'_>, key: &cst::ShapeKey<'_>) -> String {
    let span = key.span();
    src.text
        .get(span.start.offset as usize..span.end.offset as usize)
        .and_then(crate::text_scan::decode_php_string_literal)
        .map_or_else(|| key.to_string(), |decoded| decoded.into_owned())
}

/// Convert a borrowed mago AST `Type` into an owned `PhpType`.
fn convert(src: &Src<'_>, ty: &cst::Type<'_>) -> PhpType {
    match ty {
        // -- Composite types --------------------------------------------------
        cst::Type::Union(_) => {
            PhpType::union_joining_shapes(spread_union_members(flatten_union(src, ty)))
        }
        cst::Type::Intersection(_) => PhpType::intersection(flatten_intersection(src, ty)),
        cst::Type::Nullable(n) => PhpType::nullable(convert(src, n.inner)),
        cst::Type::Parenthesized(p) => convert(src, p.inner),

        // -- Named / Reference types ------------------------------------------
        cst::Type::Reference(r) => {
            let name = reference_kind_name(&r.kind);
            // A hyphenated spelling no keyword covers is a pseudo-type from
            // some analyzer's vocabulary, never a class name.  `mixed` is the
            // honest reading of a type we have no model for; keeping the
            // spelling would send it through class resolution and enforce it
            // literally, so nothing would ever match it.
            if is_unmodelled_pseudo_type(name) {
                return PhpType::mixed();
            }
            match &r.parameters {
                Some(params) => {
                    let mut args: Vec<PhpType> = params
                        .entries
                        .iter()
                        .map(|e| convert(src, &e.inner))
                        .collect();
                    // PHPStan's `__benevolent<T>` wrapper marks a lenient
                    // union; it is never a class. It reads and resolves as
                    // its inner `T`, with the leniency kept as a marker the
                    // compatibility check consults.
                    if args.len() == 1 && name == "__benevolent" {
                        return PhpType::benevolent(args.pop().unwrap());
                    }
                    // PHPStan's spelling of a type that contains itself:
                    // `__recursion` refers to the innermost `__recursive<…>`
                    // around it and `__recursion<2>` to the one around that,
                    // which is how the references count already.
                    if args.len() == 1 && name == "__recursive" {
                        return PhpType::recursive(args.pop().unwrap());
                    }
                    if name == "__recursion"
                        && let [level] = args.as_slice()
                        && let Some(level) = level
                            .as_literal()
                            .and_then(LiteralValue::parse_i64)
                            .and_then(|level| u32::try_from(level).ok())
                            .filter(|level| *level > 0)
                    {
                        return PhpType::recursion(level);
                    }
                    PhpType::generic(name, args)
                }
                None if name == "__recursion" => PhpType::recursion(1),
                None => pseudo_type_expansion(name).unwrap_or_else(|| PhpType::named(atom(name))),
            }
        }

        // -- Array-like types with optional generic parameters ----------------
        cst::Type::Array(a) => convert_keyword_with_optional_generics(
            src,
            bytes_to_str(a.keyword.value),
            &a.parameters,
        ),
        cst::Type::NonEmptyArray(a) => convert_keyword_with_optional_generics(
            src,
            bytes_to_str(a.keyword.value),
            &a.parameters,
        ),
        cst::Type::AssociativeArray(a) => convert_keyword_with_optional_generics(
            src,
            bytes_to_str(a.keyword.value),
            &a.parameters,
        ),
        cst::Type::List(l) => convert_keyword_with_optional_generics(
            src,
            bytes_to_str(l.keyword.value),
            &l.parameters,
        ),
        cst::Type::NonEmptyList(l) => convert_keyword_with_optional_generics(
            src,
            bytes_to_str(l.keyword.value),
            &l.parameters,
        ),
        cst::Type::Iterable(i) => convert_keyword_with_optional_generics(
            src,
            bytes_to_str(i.keyword.value),
            &i.parameters,
        ),

        // Each value is an instance of the class its key names, which only a
        // lookup by a known key can use. The array part of it we model.
        cst::Type::ClassStringMap(_) => PhpType::named(atom("array")),

        // -- Slice: T[] -------------------------------------------------------
        cst::Type::Slice(s) => convert_with_postfix(src, s.inner, &PhpType::array_of),

        // -- Shape types ------------------------------------------------------
        cst::Type::Shape(s) => {
            let mut entries = shape_entries(src, s.fields.iter());
            // A non-empty list always has key `0`.
            if matches!(s.kind, cst::ShapeTypeKind::NonEmptyList)
                && let Some(first) = entries.first_mut()
            {
                first.optional = false;
            }

            let is_list = matches!(
                s.kind,
                cst::ShapeTypeKind::List | cst::ShapeTypeKind::NonEmptyList
            );
            // A list's keys run `0, 1, 2, …` without a gap, so an entry
            // naming any other key can never be there: an optional one is
            // dropped, and a required one leaves no value the type describes.
            if is_list
                && entries.iter().enumerate().any(|(i, entry)| {
                    entry
                        .key
                        .as_deref()
                        .is_some_and(|key| canonical_int_key(key) != Some(i as i64))
                })
            {
                let mut kept = Vec::with_capacity(entries.len());
                for entry in entries {
                    let fits = entry
                        .key
                        .as_deref()
                        .is_none_or(|key| canonical_int_key(key) == i64::try_from(kept.len()).ok());
                    if fits {
                        kept.push(entry);
                    } else if !entry.optional {
                        return PhpType::never();
                    }
                }
                entries = kept;
            }
            // A shape names its keys, not the order they come in. Entries
            // written without a key are numbered by their position, and a
            // shape keyed `0, 1, 2, …` in order is that same shape spelled
            // out, so only a shape spelling other keys leaves the order open.
            let shape = if is_list {
                PhpType::list_shape(entries)
            } else if entries.iter().any(|entry| entry.key.is_some())
                && !runtime_shape_keys(&entries).is_some_and(|keys| {
                    keys.iter()
                        .enumerate()
                        .all(|(index, key)| canonical_int_key(key) == i64::try_from(index).ok())
                })
            {
                PhpType::unordered_array_shape(entries)
            } else {
                PhpType::array_shape(entries)
            };
            let Some(additional) = &s.additional_fields else {
                return if matches!(s.kind, cst::ShapeTypeKind::NonEmptyArray) {
                    PhpType::non_empty_shape(shape)
                } else {
                    shape
                };
            };
            // `...` alone leaves the other entries unconstrained, and
            // `...<V>` names only their value type.
            let mut params: Vec<PhpType> = additional
                .parameters
                .iter()
                .flat_map(|params| params.entries.iter())
                .map(|e| convert(src, &e.inner))
                .collect();
            let (key, value) = match params.len() {
                2 => {
                    let value = params.pop().unwrap();
                    (params.pop().unwrap(), value)
                }
                1 if is_list => (PhpType::int(), params.pop().unwrap()),
                1 => (PhpType::named(atom("array-key")), params.pop().unwrap()),
                _ if is_list => (PhpType::int(), PhpType::mixed()),
                _ => (PhpType::named(atom("array-key")), PhpType::mixed()),
            };
            PhpType::unsealed_shape(shape, key, value)
        }

        // -- Object type (with optional shape) --------------------------------
        cst::Type::Object(o) => match &o.properties {
            Some(props) => {
                let entries = shape_entries(src, props.fields.iter());
                PhpType::object_shape(entries)
            }
            None => PhpType::object(),
        },

        // -- Callable types ---------------------------------------------------
        cst::Type::Callable(c) => {
            let return_type = c
                .specification
                .as_ref()
                .and_then(|spec| spec.return_type.as_ref())
                .map(|rt| convert(src, rt.return_type));
            convert_callable(src, c, return_type)
        }

        // -- Conditional types ------------------------------------------------
        cst::Type::Conditional(c) => {
            let condition = convert(src, c.target);
            // Psalm reads a bare `falsy` in a condition as the falsy values,
            // which `empty` spells. `\falsy` stays a class.
            let condition = if matches!(condition.raw_kind(), TypeKind::Named(n) if n.as_str() == "falsy")
            {
                PhpType::named(crate::atom::atom("empty"))
            } else {
                condition
            };
            let then_type = convert(src, c.then);
            let else_type = convert(src, c.r#else);
            let subject = convert(src, c.subject);
            match literal_subject_satisfies(&subject, &condition) {
                Some(satisfied) if satisfied ^ c.is_negated() => then_type,
                Some(_) => else_type,
                None => PhpType::conditional(
                    // The syntax tree prints a type operator's parameter
                    // list with its brackets doubled (`value-of<<T>>`).
                    if matches!(subject.kind(), TypeKind::KeyOf(_) | TypeKind::ValueOf(_)) {
                        subject.to_string()
                    } else if subject.is_named(FUNC_NUM_ARGS_PLACEHOLDER) {
                        FUNC_NUM_ARGS_SUBJECT.to_string()
                    } else {
                        c.subject.to_string()
                    },
                    c.is_negated(),
                    condition,
                    then_type,
                    else_type,
                ),
            }
        }

        // -- class-string / interface-string ----------------------------------
        cst::Type::ClassString(c) => {
            let inner = c.parameter.as_ref().map(|p| convert(src, &p.entry.inner));
            PhpType::class_string(inner)
        }
        cst::Type::InterfaceString(i) => {
            let inner = i.parameter.as_ref().map(|p| convert(src, &p.entry.inner));
            PhpType::interface_string(inner)
        }
        // String refinements like any other; the parameterised form keeps
        // the class it names as a generic argument.
        cst::Type::EnumString(e) => {
            let name = normalize_keyword_casing(bytes_to_str(e.keyword.value));
            match &e.parameter {
                Some(p) => PhpType::generic(&name, vec![convert(src, &p.entry.inner)]),
                None => pseudo_type_expansion(&name).unwrap_or_else(|| PhpType::named(atom(&name))),
            }
        }
        cst::Type::TraitString(t) => {
            let name = normalize_keyword_casing(bytes_to_str(t.keyword.value));
            match &t.parameter {
                Some(p) => PhpType::generic(&name, vec![convert(src, &p.entry.inner)]),
                None => PhpType::named(atom(&name)),
            }
        }

        // -- key-of / value-of ------------------------------------------------
        // Evaluated as soon as the operand is concrete: `key-of<array{a: int}>`
        // is the union `'a'`, and only the unevaluated form (a class constant,
        // an unsubstituted template) survives as `KeyOf`/`ValueOf` for a later
        // pass to finish.
        cst::Type::KeyOf(k) => evaluate_key_of(&convert(src, &k.parameter.entry.inner)),
        cst::Type::ValueOf(v) => evaluate_value_of(&convert(src, &v.parameter.entry.inner)),

        // -- int-mask / int-mask-of -------------------------------------------
        cst::Type::IntMask(m) => evaluate_int_mask(
            atom(&normalize_keyword_casing(bytes_to_str(m.keyword.value))),
            m.parameters
                .entries
                .iter()
                .map(|e| convert(src, &e.inner))
                .collect(),
        ),
        cst::Type::IntMaskOf(m) => evaluate_int_mask(
            atom(&normalize_keyword_casing(bytes_to_str(m.keyword.value))),
            vec![convert(src, &m.parameter.entry.inner)],
        ),

        // -- int range --------------------------------------------------------
        cst::Type::IntRange(r) => PhpType::int_range(r.min.to_string(), r.max.to_string()),

        // -- Index access: T[K] -----------------------------------------------
        cst::Type::IndexAccess(i) => convert_with_postfix(src, i.target, &|target| {
            PhpType::index_access(target, convert(src, i.index))
        }),

        // -- Variable (e.g. $this in conditional types) -----------------------
        cst::Type::Variable(v) | cst::Type::ThisVariable(v) => {
            PhpType::named(atom(bytes_to_str(v.value)))
        }

        // -- Literal types ----------------------------------------------------
        cst::Type::LiteralInt(l) => PhpType::literal_int(bytes_to_str(l.raw)),
        cst::Type::LiteralFloat(l) => PhpType::literal_float(bytes_to_str(l.raw)),
        cst::Type::LiteralString(l) => PhpType::literal_string_raw(bytes_to_str(l.raw)),

        // -- Wildcard: PHPStan's bivariant `*` / `_` --------------------------
        // `Relation<TRelatedModel, *, *>` means "any type" in that generic
        // position, which is exactly `mixed` for our purposes.
        cst::Type::Wildcard(_) => PhpType::mixed(),

        // -- Negated / Posited literals (e.g. -42, +42) -----------------------
        cst::Type::Negated(n) => literal_number_type(format!("-{}", n.operand)),
        cst::Type::Posited(p) => literal_number_type(format!("+{}", p.operand)),

        cst::Type::EmptyScalar(k) | cst::Type::NonEmptyScalar(k) => {
            let name = bytes_to_str(k.value);
            pseudo_type_expansion(name).unwrap_or_else(|| PhpType::named(atom(name)))
        }

        // -- Keyword types → Named -------------------------------------------
        cst::Type::Mixed(k)
        | cst::Type::NonEmptyMixed(k)
        | cst::Type::Null(k)
        | cst::Type::Void(k)
        | cst::Type::Never(k)
        | cst::Type::Resource(k)
        | cst::Type::ClosedResource(k)
        | cst::Type::OpenResource(k)
        | cst::Type::True(k)
        | cst::Type::False(k)
        | cst::Type::Bool(k)
        | cst::Type::Float(k)
        | cst::Type::Int(k)
        | cst::Type::PositiveInt(k)
        | cst::Type::NegativeInt(k)
        | cst::Type::NonPositiveInt(k)
        | cst::Type::NonNegativeInt(k)
        | cst::Type::NonZeroInt(k)
        | cst::Type::String(k)
        | cst::Type::StringableObject(k)
        | cst::Type::ArrayKey(k)
        | cst::Type::Numeric(k)
        | cst::Type::Scalar(k)
        | cst::Type::CallableString(k)
        | cst::Type::LowercaseCallableString(k)
        | cst::Type::UppercaseCallableString(k)
        | cst::Type::CallableArray(k)
        | cst::Type::CallableObject(k)
        | cst::Type::NumericString(k)
        | cst::Type::DecimalIntString(k)
        | cst::Type::NonDecimalIntString(k)
        | cst::Type::NonEmptyString(k)
        | cst::Type::NonEmptyLowercaseString(k)
        | cst::Type::LowercaseString(k)
        | cst::Type::NonEmptyUppercaseString(k)
        | cst::Type::UppercaseString(k)
        | cst::Type::TruthyString(k)
        | cst::Type::NonFalsyString(k)
        | cst::Type::UnspecifiedLiteralInt(k)
        | cst::Type::UnspecifiedLiteralString(k)
        | cst::Type::UnspecifiedLiteralFloat(k)
        | cst::Type::NonEmptyUnspecifiedLiteralString(k) => {
            let canonical = normalize_keyword_casing(bytes_to_str(k.value));
            if let Some(expansion) = pseudo_type_expansion(&canonical) {
                return expansion;
            }
            match unmodelled_refinement_base(&canonical) {
                Some(base) => PhpType::named(atom(base)),
                None => PhpType::named(atom(&canonical)),
            }
        }

        // -- Catch-all for anything else (non_exhaustive) ---------------------
        other => PhpType::raw(other.to_string()),
    }
}

/// The type a PHPDoc pseudo-type is shorthand for, spelled out in types the
/// engine models directly.
///
/// `enum-string` is the class-string of an enum, and the two scalar halves
/// split `scalar` by truthiness the way PHPStan does: `empty-scalar` lists
/// the falsy scalars, `non-empty-scalar` keeps every `float` (PHPStan does
/// not exclude `0.0`).  Matched in lowercase only, like the other
/// PHPDoc-only pseudo-types.
fn pseudo_type_expansion(name: &str) -> Option<PhpType> {
    Some(match name {
        // Fully qualified: a bare `UnitEnum` would be resolved against the
        // docblock's own namespace.
        "enum-string" => PhpType::class_string(Some(PhpType::named(atom("\\UnitEnum")))),
        "empty-scalar" => PhpType::union(vec![
            PhpType::literal_int("0"),
            PhpType::literal_float("0.0"),
            PhpType::literal_string_value(""),
            PhpType::literal_string_value("0"),
            PhpType::false_(),
        ]),
        "non-empty-scalar" => PhpType::union(vec![
            PhpType::float(),
            PhpType::int_range("min", "-1"),
            PhpType::int_range("1", "max"),
            PhpType::non_falsy_string(),
            PhpType::true_(),
        ]),
        // A string refinement that is also non-empty is the intersection of
        // the two, which is how one built any other way reads.
        "non-empty-literal-string" => {
            PhpType::intersection(vec![PhpType::literal_string(), PhpType::non_empty_string()])
        }
        "non-empty-lowercase-string" => PhpType::intersection(vec![
            PhpType::lowercase_string(),
            PhpType::non_empty_string(),
        ]),
        "non-empty-uppercase-string" => PhpType::intersection(vec![
            PhpType::non_empty_string(),
            PhpType::uppercase_string(),
        ]),
        _ => return None,
    })
}

/// Apply a postfix to the innermost unparenthesized callable return type.
/// Mago binds `[]` and `[K]` outside `callable(): T`; PHPStan's phpdoc-parser
/// binds them to `T`. A parenthesized callable is left alone, so
/// `(callable(): T)[]` stays an array of callables. Composing postfixes
/// preserves their order without allocating an intermediate list or
/// rebuilding a callable twice.
fn convert_with_postfix(
    src: &Src<'_>,
    ty: &cst::Type<'_>,
    postfix: &dyn Fn(PhpType) -> PhpType,
) -> PhpType {
    match ty {
        cst::Type::Slice(s) => {
            convert_with_postfix(src, s.inner, &|inner| postfix(PhpType::array_of(inner)))
        }
        cst::Type::IndexAccess(i) => convert_with_postfix(src, i.target, &|target| {
            postfix(PhpType::index_access(target, convert(src, i.index)))
        }),
        cst::Type::Callable(c)
            if let Some(spec) = &c.specification
                && let Some(rt) = &spec.return_type =>
        {
            let return_type = convert_with_postfix(src, rt.return_type, postfix);
            convert_callable(src, c, Some(return_type))
        }
        _ => postfix(convert(src, ty)),
    }
}

/// Convert a callable with its already-converted return type.
fn convert_callable(
    src: &Src<'_>,
    c: &cst::CallableType<'_>,
    return_type: Option<PhpType>,
) -> PhpType {
    // A signature on `callable-object` is not modelled: a callable type would
    // lose that the value is an object.
    if matches!(c.kind, cst::CallableTypeKind::CallableObject) {
        return PhpType::named(atom("callable-object"));
    }
    // `pure-callable` / `pure-closure` name a callable whose purity we
    // do not model; the callable part of them we do.
    let written = bytes_to_str(c.keyword.value);
    let kind = unmodelled_refinement_base(written).unwrap_or(written);
    match &c.specification {
        Some(spec) => {
            let params: Vec<CallableParam> = spec
                .parameters
                .entries
                .iter()
                .map(|p| {
                    let type_hint = match &p.parameter_type {
                        Some(t) => convert(src, t),
                        None => PhpType::mixed(),
                    };
                    CallableParam {
                        name: p.variable.as_ref().map(|v| atom(bytes_to_str(v.value))),
                        type_hint,
                        optional: p.is_optional(),
                        variadic: p.is_variadic(),
                        by_ref: p.is_by_reference(),
                        out_type: None,
                    }
                })
                .collect();
            let offset = c.keyword.span.start.offset;
            let Some((_, templates)) = src.callable_templates.iter().find(|(at, _)| *at == offset)
            else {
                return PhpType::callable_spec(kind, params, return_type);
            };
            let own = |ty: &PhpType| mark_callable_templates(ty, templates);
            PhpType::callable_type(CallableType {
                kind: atom(kind),
                params: params
                    .into_iter()
                    .map(|p| CallableParam {
                        type_hint: own(&p.type_hint),
                        ..p
                    })
                    .collect(),
                return_type: return_type.as_ref().map(own),
                templates: templates.clone(),
                binding: ClosureBinding::Unknown,
            })
        }
        None => PhpType::named(atom(kind)),
    }
}

/// `ty` with every name in `templates` read as that template rather than
/// a class, except inside a nested callable that declares the same name
/// again.
fn mark_callable_templates(ty: &PhpType, templates: &[CallableTemplate]) -> PhpType {
    match ty.raw_kind() {
        TypeKind::Named(name) => match templates.iter().find(|t| t.name == *name) {
            Some(t) => {
                PhpType::template_param(t.name, t.bound.clone().unwrap_or_else(PhpType::mixed))
            }
            None => ty.clone(),
        },
        TypeKind::Callable(c) if !c.templates.is_empty() => {
            let outer: Vec<CallableTemplate> = templates
                .iter()
                .filter(|t| !c.templates.iter().any(|inner| inner.name == t.name))
                .cloned()
                .collect();
            ty.map_children(&|child| mark_callable_templates(child, &outer))
        }
        _ => ty.map_children(&|child| mark_callable_templates(child, templates)),
    }
}

/// The conversion context: the text the syntax tree was parsed from, and
/// the template lists [`extract_callable_templates`] lifted out of it,
/// keyed by the offset of the callable keyword each belongs to.
struct Src<'a> {
    text: &'a str,
    callable_templates: &'a [LiftedTemplates],
}

/// A callable's template list, keyed by the offset of its keyword in the
/// text handed to the parser.
type LiftedTemplates = (u32, Vec<CallableTemplate>);

/// Lift every callable template list (`Closure<T of Foo>(T): T`) out of
/// `input`, which the PHPDoc grammar has no place for, returning the text
/// without them and each list keyed by the offset its keyword ends up at.
///
/// A `<…>` only counts when a callable keyword stands right before it and a
/// parameter list right after, so `Closure<int>` stays the generic it reads
/// as.  Returns `None` when there is nothing to lift.
fn extract_callable_templates(input: &str) -> Option<(String, Vec<LiftedTemplates>)> {
    if !input.contains('<') {
        return None;
    }
    let mut out = String::new();
    let mut lifted: Vec<LiftedTemplates> = Vec::new();
    let mut cursor = 0;
    let mut search = 0;
    while let Some(open) = input[search..].find('<').map(|i| search + i) {
        search = open + 1;
        let Some(keyword_len) = callable_keyword_before(&input[..open]) else {
            continue;
        };
        let Some(close) = matching_angle(input, open) else {
            continue;
        };
        if !input[close + 1..].trim_start().starts_with('(') {
            continue;
        }
        let Some(templates) = parse_callable_template_list(&input[open + 1..close]) else {
            continue;
        };
        out.push_str(&input[cursor..open]);
        lifted.push(((out.len() - keyword_len) as u32, templates));
        cursor = close + 1;
        search = cursor;
    }
    if lifted.is_empty() {
        return None;
    }
    out.push_str(&input[cursor..]);
    Some((out, lifted))
}

/// The length of the callable keyword `head` ends with (`Closure`,
/// `\Closure`, `callable`, …), leading backslash included, when it ends
/// with one that is not the tail of a longer name.
fn callable_keyword_before(head: &str) -> Option<usize> {
    let start = head
        .rfind(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '\\')))
        .map_or(0, |i| i + 1);
    let word = &head[start..];
    let bare = word.strip_prefix('\\').unwrap_or(word);
    CALLABLE_KEYWORDS
        .iter()
        .any(|k| bare.eq_ignore_ascii_case(k))
        .then_some(word.len())
}

/// The index of the `>` that closes the `<` at `open`.
fn matching_angle(input: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in input[open..].char_indices() {
        match c {
            '<' | '(' | '{' | '[' => depth += 1,
            '>' | ')' | '}' | ']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return (c == '>').then_some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Read a callable's template list (`T of Foo, U`) as written between the
/// angle brackets, or `None` when an entry is not a template declaration.
fn parse_callable_template_list(list: &str) -> Option<Vec<CallableTemplate>> {
    let mut templates = Vec::new();
    for entry in template_list_entries(list) {
        let entry = entry.trim();
        // A default (`T = int`) is not something a call needs.
        let entry = entry.split_once('=').map_or(entry, |(head, _)| head).trim();
        let (name, bound) = match entry.split_once(char::is_whitespace) {
            Some((name, rest)) => {
                let rest = rest.trim_start();
                let bound = rest
                    .strip_prefix("of ")
                    .or_else(|| rest.strip_prefix("as "))?
                    .trim();
                (name, Some(PhpType::try_parse(bound)?))
            }
            None => (entry, None),
        };
        if name.is_empty()
            || !name.chars().all(|c| c.is_alphanumeric() || c == '_')
            || name.starts_with(|c: char| c.is_ascii_digit())
        {
            return None;
        }
        templates.push(CallableTemplate {
            name: atom(name),
            bound,
        });
    }
    (!templates.is_empty()).then_some(templates)
}

/// `list` split at the commas outside any brackets, angle brackets
/// included.
fn template_list_entries(list: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (i, c) in list.char_indices() {
        match c {
            '<' | '(' | '{' | '[' => depth += 1,
            '>' | ')' | '}' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&list[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&list[start..]);
    parts
}

/// Convert a keyword type that has optional generic parameters (like
/// `array`, `array<int>`, `list<string>`, `non-empty-array<int, string>`,
/// `iterable<K, V>`).
fn convert_keyword_with_optional_generics(
    src: &Src<'_>,
    keyword: &str,
    parameters: &Option<cst::GenericParameters<'_>>,
) -> PhpType {
    let canonical = normalize_keyword_casing(keyword);
    match parameters {
        Some(params) => {
            let mut args: Vec<PhpType> = params
                .entries
                .iter()
                .map(|e| convert(src, &e.inner))
                .collect();
            // `array<K of Foo, V<K>>` names its key type for the value to
            // refer to. Which key goes with which value is not modelled, so
            // the name reads as its bound.
            if let Some(template) = params.entries.first().and_then(|e| e.template.as_ref())
                && let Some((key, values)) = args.split_first_mut()
            {
                let name = bytes_to_str(template.name.value).to_owned();
                let bound = std::collections::HashMap::from([(name, key.clone())]);
                for value in values {
                    *value = value.substitute(&bound);
                }
            }
            PhpType::generic(&canonical, args)
        }
        None => PhpType::named(atom(&canonical)),
    }
}

/// Convert the fields of an `array{…}` or `object{…}` shape to
/// [`ShapeEntry`] values.
///
/// A key written twice is one key, as it is in an array literal: the later
/// field replaces the earlier one where that one stood.
fn shape_entries<'a, 'ast: 'a>(
    src: &Src<'_>,
    fields: impl Iterator<Item = &'a cst::ShapeField<'ast>>,
) -> Vec<ShapeEntry> {
    let mut entries: Vec<ShapeEntry> = Vec::new();
    for field in fields {
        let entry = ShapeEntry {
            key: field.key.as_ref().map(|k| shape_key_text(src, &k.key)),
            optional: field.is_optional(),
            value_type: convert(src, field.value),
        };
        match entry
            .key
            .as_ref()
            .and_then(|key| entries.iter_mut().find(|e| e.key.as_ref() == Some(key)))
        {
            Some(existing) => *existing = entry,
            None => entries.push(entry),
        }
    }
    entries
}

/// The members of a docblock union with each nested group spread into it:
/// a parenthesized `(100|101)` and a `?int` give their own members, and a
/// `never` adds nothing beside the others. The `null` of a `?int` goes last,
/// so `?int|string` lists its members the way `int|string|null` does.
fn spread_union_members(members: Vec<PhpType>) -> Vec<PhpType> {
    let nested = |m: &PhpType| {
        matches!(m.kind(), TypeKind::Union(_) | TypeKind::Nullable(_)) || m.is_never()
    };
    if !members.iter().any(nested) {
        return members;
    }
    let mut spread = Vec::with_capacity(members.len() + 1);
    let mut nullable = false;
    for member in members {
        match member.kind() {
            TypeKind::Union(inner) => spread.extend(inner.iter().cloned()),
            TypeKind::Nullable(inner) => {
                spread.push(PhpType::clone(inner));
                nullable = true;
            }
            _ if member.is_never() => {}
            _ => spread.push(member),
        }
    }
    if nullable {
        spread.push(PhpType::null());
    }
    if spread.is_empty() {
        spread.push(PhpType::never());
    }
    spread
}

/// Recursively flatten a left-leaning binary union tree into a flat `Vec`.
fn flatten_union(src: &Src<'_>, ty: &cst::Type<'_>) -> Vec<PhpType> {
    flatten_binary(src, ty, |ty| match ty {
        cst::Type::Union(u) => Some((u.left, u.right)),
        _ => None,
    })
}

/// Recursively flatten a left-leaning binary intersection tree into a flat `Vec`.
fn flatten_intersection(src: &Src<'_>, ty: &cst::Type<'_>) -> Vec<PhpType> {
    flatten_binary(src, ty, |ty| match ty {
        cst::Type::Intersection(i) => Some((i.left, i.right)),
        _ => None,
    })
}

/// Flatten a left-leaning binary type tree, with `split` naming the two
/// sides of the node kind being flattened.
///
/// Anything `split` does not recognise is a leaf and is converted as it
/// stands.
fn flatten_binary<'ast>(
    src: &Src<'_>,
    ty: &cst::Type<'ast>,
    split: impl Copy + Fn(&cst::Type<'ast>) -> Option<(&'ast cst::Type<'ast>, &'ast cst::Type<'ast>)>,
) -> Vec<PhpType> {
    match split(ty) {
        Some((left, right)) => {
            let mut types = flatten_binary(src, left, split);
            types.extend(flatten_binary(src, right, split));
            types
        }
        None => vec![convert(src, ty)],
    }
}

/// Decide a conditional whose subject is a literal value (`5 is int`,
/// `true is true`), which needs no argument to settle.
///
/// Returns `None` when the subject is not a literal, or when the condition
/// names something a literal could still satisfy without being a subtype of
/// it as written: a class, a template, or `callable` (a string can name a
/// function).
fn literal_subject_satisfies(subject: &PhpType, condition: &PhpType) -> Option<bool> {
    let is_literal = subject.as_literal().is_some()
        || subject.is_true()
        || subject.is_false()
        || subject.is_null();
    if !is_literal {
        return None;
    }
    if subject.is_subtype_of(condition) {
        return Some(true);
    }
    let settled_by_value = condition
        .union_members()
        .iter()
        .all(|member| member.is_primitive_scalar() && !member.is_callable());
    settled_by_value.then_some(false)
}

// ---------------------------------------------------------------------------
// Type operator evaluation (key-of, value-of, T[K], int-mask)
// ---------------------------------------------------------------------------

/// The most values a bitmask is spelled out as before it widens to the range
/// it spans, as PHPStan's `CALCULATE_SCALARS_LIMIT` does.
const INT_MASK_VALUE_LIMIT: usize = 128;

/// Evaluate `int-mask<A, B>` / `int-mask-of<A|B>` (`name` is the keyword as
/// written) once every flag is a known integer: every value a bitwise OR of
/// the flags can produce, as a range when they are contiguous.
///
/// A flag still to be read (a class or global constant, a template) keeps
/// the mask standing for a later pass to finish.  Flags that are known but
/// not all integers make no mask, and read as `int`.
pub(crate) fn evaluate_int_mask(name: Atom, args: Vec<PhpType>) -> PhpType {
    let mut flags: Vec<i64> = Vec::new();
    let mut all_ints = true;
    for arg in &args {
        for member in arg.union_members() {
            match member.as_literal().and_then(LiteralValue::parse_i64) {
                Some(flag) => flags.push(flag),
                None => all_ints = false,
            }
        }
    }
    if all_ints && !flags.is_empty() {
        return int_mask_values(&flags);
    }
    if args.iter().any(PhpType::needs_constant_evaluation) {
        return PhpType::generic_atom(name, args);
    }
    PhpType::int()
}

fn int_mask_values(flags: &[i64]) -> PhpType {
    let mut values: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
    values.insert(0);
    for &flag in flags {
        if values.contains(&flag) {
            continue;
        }
        let combined: Vec<i64> = values.iter().map(|value| value | flag).collect();
        values.extend(combined);
        if values.len() > INT_MASK_VALUE_LIMIT {
            // The flags set so far already overflow the limit, so the mask is
            // the range its values span: for non-negative flags `0` up to
            // all of them at once.  A negative flag spans too much to name.
            if flags.iter().any(|flag| *flag < 0) {
                return PhpType::int();
            }
            let max = flags.iter().fold(0, |acc, flag| acc | flag);
            return PhpType::int_range("0", max.to_string());
        }
    }
    let (min, max) = match (values.first(), values.last()) {
        (Some(min), Some(max)) => (*min, *max),
        _ => return PhpType::int(),
    };
    if min == max {
        return PhpType::literal_int(min.to_string());
    }
    if usize::try_from(max - min).is_ok_and(|span| span == values.len() - 1) {
        return PhpType::int_range(min.to_string(), max.to_string());
    }
    PhpType::union(
        values
            .into_iter()
            .map(|value| PhpType::literal_int(value.to_string()))
            .collect(),
    )
}

/// Evaluate `key-of<T>` when `T` is a concrete array or shape type.
///
/// - `key-of<array{a: int, b: string}>` → `'a'|'b'`
/// - `key-of<array{'x', 5: 'y'}>` → `0|5`
/// - `key-of<array<string, mixed>>` → `string`
/// - `key-of<array<mixed>>` → `array-key`
/// - `key-of<list<T>>` → `int`
/// - `key-of<list<int>|array{a: int}>` → `int|'a'`
/// - Otherwise returns `key-of<T>` unchanged.
pub(crate) fn evaluate_key_of(resolved: &PhpType) -> PhpType {
    match resolved.kind() {
        TypeKind::ArrayShape(entries, _) => {
            // An unkeyed entry takes the next free integer key, one past the
            // largest before it (a string key does not move it), and PHP
            // stores a decimal-integer string key as the integer itself, so
            // both come back as int literals.
            let mut next_index: i64 = 0;
            let mut keys: Vec<PhpType> = entries
                .iter()
                .map(|e| match e.key.as_deref() {
                    None => {
                        let key = PhpType::literal_int(next_index.to_string());
                        next_index = next_index.saturating_add(1);
                        key
                    }
                    Some(key) => {
                        if let Some(index) = canonical_int_key(key) {
                            next_index = next_index.max(index.saturating_add(1));
                        }
                        shape_key_literal(key).unwrap_or_else(|| PhpType::named(atom("array-key")))
                    }
                })
                .collect();
            dedup_types(&mut keys);
            if keys.is_empty() {
                PhpType::named(atom("never"))
            } else {
                PhpType::union(keys)
            }
        }
        // `key-of<A|B>` is every key either member can have.  Only folded
        // when every member folds, so an operand still waiting on a
        // constant or template keeps the operator for a later pass.
        TypeKind::Union(members) => {
            let mut keys = Vec::with_capacity(members.len());
            for member in members {
                let key = evaluate_key_of(member);
                if matches!(key.kind(), TypeKind::KeyOf(_)) {
                    return PhpType::key_of(resolved.clone());
                }
                keys.push(key);
            }
            dedup_types(&mut keys);
            PhpType::union(keys)
        }
        TypeKind::Generic(g) => {
            let n = g.name.to_ascii_lowercase();
            match n.as_str() {
                "array" | "non-empty-array" if g.args.len() == 2 => g.args[0].clone(),
                // The single-argument form leaves the keys unconstrained.
                "array" | "non-empty-array" if g.args.len() == 1 => {
                    PhpType::named(atom("array-key"))
                }
                "list" | "non-empty-list" => PhpType::named(atom("int")),
                _ => PhpType::key_of(resolved.clone()),
            }
        }
        TypeKind::Array(_) => PhpType::named(atom("array-key")),
        _ if holds_no_array(resolved) => PhpType::mixed(),
        _ => PhpType::key_of(resolved.clone()),
    }
}

/// Whether no value of `ty` can be an array, which leaves `key-of<ty>` and
/// `value-of<ty>` describing nothing.  PHPStan reads them as an error type,
/// so a parameter declared that way keeps its native hint; `mixed` gives the
/// same result here.
fn holds_no_array(ty: &PhpType) -> bool {
    match ty.kind() {
        TypeKind::Union(members) => members.iter().all(holds_no_array),
        TypeKind::Literal(_)
        | TypeKind::IntRange(..)
        | TypeKind::ClassString(_)
        | TypeKind::InterfaceString(_) => true,
        _ => ty.is_string_type() || ty.is_int() || ty.is_float() || ty.is_bool() || ty.is_null(),
    }
}

/// Whether PHP stores an array key written as this string as an integer:
/// a decimal integer with no sign on zero, no leading zeros, and no
/// surrounding whitespace, within the platform integer range.
pub(crate) fn is_canonical_int_key(key: &str) -> bool {
    canonical_int_key(key).is_some()
}

/// The integer a shape key names, when [`is_canonical_int_key`] says PHP
/// stores it as one.
pub(crate) fn canonical_int_key(key: &str) -> Option<i64> {
    // Asked of every key of every shape compared, nearly all of which the
    // first character rules out.
    let digits = key.strip_prefix('-').unwrap_or(key);
    match digits.as_bytes() {
        [b'0'] if key == "0" => Some(0),
        [b'1'..=b'9', ..] => key.parse().ok(),
        _ => None,
    }
}

/// Evaluate `value-of<T>` when `T` is a concrete array or shape type.
///
/// - `value-of<array{a: int, b: string}>` → `int|string`
/// - `value-of<array<string, User>>` → `User`
/// - Otherwise returns `value-of<T>` unchanged.
pub(crate) fn evaluate_value_of(resolved: &PhpType) -> PhpType {
    match resolved.kind() {
        TypeKind::ArrayShape(entries, _) => {
            let mut values: Vec<PhpType> = entries.iter().map(|e| e.value_type.clone()).collect();
            // Deduplicate the whole value set (not just adjacent duplicates),
            // so `array{a: int, b: string, c: int}` yields `int|string`.
            dedup_types(&mut values);
            if values.is_empty() {
                PhpType::named(atom("never"))
            } else {
                PhpType::union(values)
            }
        }
        TypeKind::Generic(g) => {
            let n = g.name.to_ascii_lowercase();
            match n.as_str() {
                "array" | "non-empty-array" if g.args.len() == 2 => g.args[1].clone(),
                "array" | "non-empty-array" | "list" | "non-empty-list" if g.args.len() == 1 => {
                    g.args[0].clone()
                }
                _ => PhpType::value_of(resolved.clone()),
            }
        }
        TypeKind::Array(inner) => inner.clone(),
        _ if holds_no_array(resolved) => PhpType::mixed(),
        _ => PhpType::value_of(resolved.clone()),
    }
}

/// Evaluate indexed access `T[K]` when both operands are concrete.
///
/// - `array{a: int, b: string}['a']` → `int`
/// - `array{a: int, b: string}[key-of<...>]` → `int|string` (all values)
/// - Otherwise returns `T[K]` unchanged.
pub(crate) fn evaluate_index_access(base: &PhpType, index: &PhpType) -> PhpType {
    if let TypeKind::ArrayShape(entries, _) = base.kind() {
        // If index is a literal string key, look it up directly.
        if let Some(bare_key) = literal_or_named_shape_key(index) {
            for entry in entries {
                if entry.key.as_deref() == Some(bare_key.as_str()) {
                    return entry.value_type.clone();
                }
            }
        }
        // An int offset names an entry written with that key, or the
        // unkeyed entry sitting at that position (`array{'a', 'b'}[1]`).
        if let TypeKind::Literal(lit) = index.kind()
            && let LiteralValue::Int(raw) = &**lit
        {
            for (position, entry) in entries.iter().enumerate() {
                let matches = match entry.key.as_deref() {
                    Some(key) => key == &**raw,
                    None => position.to_string() == **raw,
                };
                if matches {
                    return entry.value_type.clone();
                }
            }
        }
        // If index is a union of literals, collect their value types.
        if let TypeKind::Union(members) = index.kind() {
            let mut values: Vec<PhpType> = Vec::new();
            for member in members {
                if let Some(bare_key) = literal_or_named_shape_key(member) {
                    for entry in entries {
                        if entry.key.as_deref() == Some(bare_key.as_str())
                            && !values.contains(&entry.value_type)
                        {
                            values.push(entry.value_type.clone());
                        }
                    }
                }
            }
            if !values.is_empty() {
                return PhpType::union(values);
            }
        }
    }
    // Generic array: T[K] where T is array<K2, V> → V
    if let TypeKind::Generic(g) = base.kind() {
        let n = g.name.to_ascii_lowercase();
        match n.as_str() {
            "array" | "non-empty-array" if g.args.len() == 2 => return g.args[1].clone(),
            "array" | "non-empty-array" | "list" | "non-empty-list" if g.args.len() == 1 => {
                return g.args[0].clone();
            }
            _ => {}
        }
    }
    PhpType::index_access(base.clone(), index.clone())
}

pub(crate) fn literal_or_named_shape_key(ty: &PhpType) -> Option<String> {
    match ty.kind() {
        TypeKind::Literal(lit) => lit.string_content().map(Cow::into_owned),
        TypeKind::Named(key) => Some(key.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod plain_name_tests {
    use super::*;

    #[test]
    fn fast_path_matches_full_parser() {
        let names = [
            "Foo",
            "foo",
            "Foo\\Bar",
            "\\Foo",
            "Foo\\",
            "Int",
            "INT",
            "Array",
            "List",
            "list",
            "Integer",
            "integer",
            "Number",
            "number",
            "Scalar",
            "Resource",
            "Numeric",
            "Mixed",
            "Self",
            "STATIC",
            "Parent",
            "Iterable",
            "Callable",
            "Object",
            "Null",
            "Never",
            "Void",
            "True",
            "False",
            "Key",
            "Min",
            "Max",
            "Empty",
            "Class",
            "Collection",
            "_x",
            "Foo1",
            "Foo\\1a",
            "Boolean",
            "Double",
            "Real",
            "Float",
            "Bool",
            "String",
            "New",
            "Global",
            "Const",
            "Readonly",
            "Äpfel",
            "Foo\\\\Bar",
        ];
        for n in names {
            if super::super::keywords::is_plain_class_name(n) {
                let slow = parse_type_text(n);
                assert_eq!(Some(PhpType::named(atom(n))), slow, "{n}");
            }
        }
    }
}
