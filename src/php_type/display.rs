//! `Display` implementations.

use super::*;

// ---------------------------------------------------------------------------
// Display
// ---------------------------------------------------------------------------

impl fmt::Display for PhpType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.raw_kind() {
            // The leniency marker is a note about where the type came from,
            // not something a developer reading `string|false` should see.
            TypeKind::Benevolent(inner) => write!(f, "{inner}"),
            // The name is the string it spells, as PHPStan shows it.
            TypeKind::ClassNameLiteral(_, literal) => write!(f, "{literal}"),
            TypeKind::EnumCase(enum_type, case) => write!(f, "{enum_type}::{case}"),
            // The DQL a builder has built is not part of its type's name.
            TypeKind::DqlBuilder(class, _) => write!(f, "{class}"),
            // `new Foo()` is shown as the `Foo` it is, as PHPStan shows it.
            TypeKind::ExactClass(class) => write!(f, "{class}"),
            TypeKind::OpenNever(never, _) => write!(f, "{never}"),
            TypeKind::Subtracted(base, removed) => match removed.kind() {
                TypeKind::Union(_) | TypeKind::Nullable(_) => write!(f, "{base}~({removed})"),
                _ => write!(f, "{base}~{removed}"),
            },
            // PHPStan prints a list's key type no matter what it knows.
            TypeKind::KeyedList(list, _) => write!(f, "{list}"),
            // The ordering promise is part of the type the developer wrote,
            // so it is spelled back the same way.
            TypeKind::ListShape(inner) => match inner.kind() {
                TypeKind::ArrayShape(entries, _) => write_shape(f, "list", entries),
                _ => write!(f, "{inner}"),
            },
            // PHPStan does not print where the next append lands either.
            TypeKind::NextIndexShape(inner, _) => write!(f, "{inner}"),
            TypeKind::NonEmptyShape(inner) => match inner.kind() {
                TypeKind::ArrayShape(entries, _) => write_shape(f, "non-empty-array", entries),
                _ => write!(f, "{inner}"),
            },
            TypeKind::UnsealedShape(unsealed) => {
                let (base, entries) = match unsealed.shape.kind() {
                    TypeKind::ArrayShape(entries, _) if unsealed.shape.is_list_shape() => {
                        ("list", entries)
                    }
                    TypeKind::ArrayShape(entries, _) => ("array", entries),
                    _ => return write!(f, "{}", unsealed.shape),
                };
                write!(f, "{base}{{")?;
                for entry in entries.iter() {
                    write!(f, "{entry}, ")?;
                }
                // A tail that says nothing about the other entries is
                // spelled the way it is written, as a bare `...`.
                if unsealed.value.is_mixed() && (base == "list" || unsealed.key.is_array_key()) {
                    write!(f, "...}}")
                } else if base == "list" {
                    write!(f, "...<{}>}}", unsealed.value)
                } else {
                    write!(f, "...<{}, {}>}}", unsealed.key, unsealed.value)
                }
            }
            TypeKind::Named(s) => write!(f, "{s}"),
            // The value is the template, whatever it is known to be.
            TypeKind::TemplateParam(name, _) => write!(f, "{name}"),
            TypeKind::StaticType(_, Some(class)) => write!(f, "static({class})"),
            TypeKind::ThisType(_, Some(class)) => write!(f, "$this({class})"),
            TypeKind::StaticType(bound, None) => write!(f, "static({bound})"),
            TypeKind::ThisType(bound, None) => write!(f, "$this({bound})"),

            TypeKind::Nullable(inner) => write!(f, "?{inner}"),

            TypeKind::Union(types) => {
                for (i, ty) in types.iter().enumerate() {
                    if i > 0 {
                        write!(f, "|")?;
                    }
                    // Wrap callable types in parentheses so
                    // `(Closure(int): string)|Foo` is not misread as
                    // `Closure(int): string|Foo`.  An intersection keeps
                    // them too: PHPDoc reads `A&B|null` either way, but a
                    // native DNF type must be written `(A&B)|null`.
                    if matches!(ty.kind(), TypeKind::Callable(_) | TypeKind::Intersection(_)) {
                        write!(f, "({ty})")?;
                    } else {
                        write!(f, "{ty}")?;
                    }
                }
                Ok(())
            }

            TypeKind::Intersection(types) => {
                for (i, ty) in types.iter().enumerate() {
                    if i > 0 {
                        write!(f, "&")?;
                    }
                    // `&` binds tighter than `|`, so a union member has to
                    // keep its parentheses: without them `(A|B)&C` reads
                    // back as `A|(B&C)`, which drops the intersection from
                    // the first branch.
                    if matches!(ty.kind(), TypeKind::Union(_) | TypeKind::Callable(_)) {
                        write!(f, "({ty})")?;
                    } else {
                        write!(f, "{ty}")?;
                    }
                }
                Ok(())
            }

            TypeKind::Generic(g) => {
                let name = &g.name;
                write!(f, "{name}<")?;
                for (i, arg) in g.args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                write!(f, ">")
            }

            TypeKind::Array(inner) => {
                if inner.is_mixed() {
                    write!(f, "array")
                } else {
                    write!(f, "array<{inner}>")
                }
            }

            TypeKind::ArrayShape(entries, _) => write_shape(f, "array", entries),

            TypeKind::ObjectShape(entries) => write_shape(f, "object", entries),

            TypeKind::Callable(c) => {
                // PHPStan marks a closure that takes no `$this` this way.
                // PHPDoc has no such type: see
                // [`PhpType::without_closure_binding`].
                if c.binding == ClosureBinding::Static && c.is_closure() {
                    let kind = c.kind.strip_prefix('\\').unwrap_or(&c.kind);
                    write!(f, "static-{kind}")?;
                } else {
                    write!(f, "{}", c.kind)?;
                }
                if !c.templates.is_empty() {
                    write!(f, "<")?;
                    for (i, template) in c.templates.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}", template.name)?;
                        if let Some(bound) = &template.bound {
                            write!(f, " of {bound}")?;
                        }
                    }
                    write!(f, ">")?;
                }
                write!(f, "(")?;
                for (i, param) in c.params.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{param}")?;
                }
                write!(f, ")")?;
                if let Some(ret) = &c.return_type {
                    // PHPDoc reads a callable's return type up to the first
                    // `|` or `&`, so a compound one keeps its parentheses:
                    // `Closure(): int|string` is `(Closure(): int)|string`.
                    // A callable returned is parenthesized too, as PHPStan
                    // prints it.
                    if matches!(
                        ret.kind(),
                        TypeKind::Union(_) | TypeKind::Intersection(_) | TypeKind::Callable(_)
                    ) {
                        write!(f, ": ({ret})")?;
                    } else {
                        write!(f, ": {ret}")?;
                    }
                }
                Ok(())
            }

            TypeKind::Conditional(c) => {
                let ConditionalType {
                    param,
                    negated,
                    condition,
                    then_type,
                    else_type,
                    // A modelling detail of how an undecided condition is
                    // answered, not part of the type's spelling.
                    undecided: _,
                } = &**c;
                if *negated {
                    write!(f, "{param} is not {condition} ? {then_type} : {else_type}")
                } else {
                    write!(f, "{param} is {condition} ? {then_type} : {else_type}")
                }
            }

            TypeKind::ClassString(inner) => match inner {
                Some(ty) => write!(f, "class-string<{ty}>"),
                None => write!(f, "class-string"),
            },

            TypeKind::InterfaceString(inner) => match inner {
                Some(ty) => write!(f, "interface-string<{ty}>"),
                None => write!(f, "interface-string"),
            },

            TypeKind::KeyOf(inner) => write!(f, "key-of<{inner}>"),

            TypeKind::ValueOf(inner) => write!(f, "value-of<{inner}>"),

            TypeKind::IntRange(min, max) => write!(f, "int<{min}, {max}>"),

            TypeKind::IndexAccess(target, index) => write!(f, "{target}[{index}]"),

            TypeKind::Literal(s) => write!(f, "{s}"),

            TypeKind::Raw(s) => write!(f, "{s}"),
            TypeKind::Recursive(recursive) => write!(f, "__recursive<{}>", recursive.body),
            TypeKind::Recursion(1) => write!(f, "__recursion"),
            TypeKind::Recursion(level) => write!(f, "__recursion<{level}>"),
            TypeKind::HasMethod(name) => write!(f, "hasMethod({name})"),
            TypeKind::HasProperty(name) => write!(f, "hasProperty({name})"),
        }
    }
}

// ---------------------------------------------------------------------------
// Spelling for the type engine
// ---------------------------------------------------------------------------

impl PhpType {
    /// This type spelled for text the type engine parses again, such as the
    /// `@var` that declares a variable in a Blade template's prologue.
    ///
    /// The `Display` form leaves the leniency marker out, which suits
    /// anything a developer reads but turns a benevolent union strict once
    /// the text is parsed back: a value accepted where it was resolved would
    /// be reported where the text is read.  This is the `Display` form with
    /// each marker spelled as the `__benevolent<…>` wrapper
    /// [`PhpType::parse`] reads it from, and with a static closure spelled
    /// as the plain `Closure(…)` the parser reads.  The wrapper is analyzer
    /// vocabulary, so this is never for a developer's own file.
    pub fn to_reparseable_string(&self) -> String {
        spell_benevolence(&self.without_closure_binding()).to_string()
    }
}

/// `ty` with each leniency marker in it replaced by the `__benevolent<…>`
/// wrapper that spells it.
fn spell_benevolence(ty: &PhpType) -> PhpType {
    match ty.raw_kind() {
        TypeKind::Benevolent(inner) => {
            PhpType::generic("__benevolent", vec![spell_benevolence(inner)])
        }
        _ if contains_benevolent(ty) => ty.map_children(&spell_benevolence),
        _ => ty.clone(),
    }
}

/// Whether a leniency marker appears anywhere in `ty`.
fn contains_benevolent(ty: &PhpType) -> bool {
    if ty.is_benevolent() {
        return true;
    }
    match ty.kind() {
        TypeKind::Nullable(inner)
        | TypeKind::Array(inner)
        | TypeKind::ClassString(Some(inner))
        | TypeKind::InterfaceString(Some(inner))
        | TypeKind::KeyOf(inner)
        | TypeKind::ValueOf(inner) => contains_benevolent(inner),
        TypeKind::Union(members) | TypeKind::Intersection(members) => {
            members.iter().any(contains_benevolent)
        }
        TypeKind::Generic(g) => g.args.iter().any(contains_benevolent),
        TypeKind::ArrayShape(entries, _) | TypeKind::ObjectShape(entries) => entries
            .iter()
            .any(|entry| contains_benevolent(&entry.value_type)),
        TypeKind::Callable(c) => {
            c.params
                .iter()
                .any(|param| contains_benevolent(&param.type_hint))
                || c.return_type.as_ref().is_some_and(contains_benevolent)
        }
        TypeKind::Conditional(c) => {
            contains_benevolent(&c.condition)
                || contains_benevolent(&c.then_type)
                || contains_benevolent(&c.else_type)
        }
        TypeKind::IndexAccess(target, index) => {
            contains_benevolent(target) || contains_benevolent(index)
        }
        _ => false,
    }
}

/// Write `base{entry, entry, …}`, the form every shape type shares.
fn write_shape(f: &mut fmt::Formatter<'_>, base: &str, entries: &[ShapeEntry]) -> fmt::Result {
    write!(f, "{base}{{")?;
    for (i, entry) in entries.iter().enumerate() {
        if i > 0 {
            write!(f, ", ")?;
        }
        write!(f, "{entry}")?;
    }
    write!(f, "}}")
}

impl fmt::Display for ShapeEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.key {
            Some(key) => {
                let opt = if self.optional { "?" } else { "" };
                let formatted_key = format_shape_key(key);
                write!(f, "{formatted_key}{opt}: {}", self.value_type)
            }
            None => write!(f, "{}", self.value_type),
        }
    }
}

/// Format a shape key for display in a type string.
///
/// Keys that are simple identifiers (alphanumeric + underscore, not starting
/// with a digit) or plain integers are emitted bare.  Keys that contain
/// special characters (spaces, newlines, backslashes, colons, braces, quotes,
/// etc.) are quoted.
///
/// The quoting has to be one PHP itself would decode back to the same key,
/// because a displayed type is re-parsed (through hover text, a `@var`
/// written into a file, a cached type string) and its keys are read as the
/// runtime values they name. Single quotes carry everything but the
/// control characters, which have no single-quoted spelling at all, so a
/// key holding one is emitted double-quoted instead of being written as an
/// escape PHP would read back as a literal backslash.
fn format_shape_key(key: &str) -> String {
    // Simple identifier-like keys: emit bare. A `-` may follow the first
    // character (`foo-bar`) but not lead, as in PHPStan's spelling.
    let is_simple = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !key.starts_with(|c: char| c.is_ascii_digit() || c == '-');
    if is_simple {
        return key.to_string();
    }
    // Integer keys: emit bare. `'+15'` and `'015'` are string keys.
    if super::is_canonical_int_key(key) {
        return key.to_string();
    }
    // A class-constant key is stored as its spelling, and written back the
    // same way so that it reads back as the constant rather than a string.
    if super::class_constant_key(key).is_some() {
        return key.to_string();
    }

    let mut out = String::with_capacity(key.len() + 2);
    if key.contains(['\n', '\r', '\t']) {
        out.push('"');
        for ch in key.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '$' => out.push_str("\\$"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                _ => out.push(ch),
            }
        }
        out.push('"');
        return out;
    }

    out.push('\'');
    for ch in key.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

impl fmt::Display for CallableParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.type_hint)?;
        // PHPStan spells a by-reference parameter `int &`.
        if self.by_ref {
            write!(f, " &")?;
        }
        if self.optional {
            write!(f, "=")?;
        } else if self.variadic {
            write!(f, "...")?;
        }
        Ok(())
    }
}
