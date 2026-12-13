use super::*;

/// Parse a type string with mago to get the canonical display form,
/// then parse with `PhpType::parse()` and verify our Display matches.
///
/// Where our display deliberately differs from mago's, use
/// [`assert_round_trip_expected`] instead.
fn assert_round_trip(input: &str) {
    // First, get mago's canonical output.
    let span = Span::new(
        FileId::zero(),
        Position::new(0),
        Position::new(input.len() as u32),
    );
    let arena = LocalArena::new();
    let mago_canonical = match mago_phpdoc_syntax::parse_type(&arena, input.as_bytes(), span) {
        Ok(ty) => ty.to_string(),
        Err(_) => {
            // If mago can't parse it, PhpType should produce Raw.
            let php_type = PhpType::parse(input);
            assert_eq!(
                php_type,
                PhpType::raw(input),
                "Unparseable input should become Raw"
            );
            return;
        }
    };

    let php_type = PhpType::parse(input);
    let our_output = php_type.to_string();
    assert_eq!(
        our_output, mago_canonical,
        "Round-trip mismatch for input: {input:?}\n  PhpType:  {php_type:?}\n  ours:     {our_output:?}\n  mago:     {mago_canonical:?}"
    );
}

/// Like [`assert_round_trip`] but compares against an explicit expected
/// string instead of mago's `Display` output, for types whose display
/// deliberately differs from mago's.
fn assert_round_trip_expected(input: &str, expected: &str) {
    let php_type = PhpType::parse(input);
    let our_output = php_type.to_string();
    assert_eq!(
        our_output, expected,
        "Round-trip mismatch for input: {input:?}\n  PhpType:  {php_type:?}\n  ours:     {our_output:?}\n  expected: {expected:?}"
    );
}

#[test]
fn round_trip_keywords() {
    let keywords = [
        "int",
        "string",
        "bool",
        "float",
        "mixed",
        "void",
        "null",
        "never",
        "true",
        "false",
        "object",
        "array",
        "callable",
        "iterable",
        "self",
        "static",
        "parent",
        "resource",
        "positive-int",
        "negative-int",
        "non-empty-string",
        "numeric-string",
        "array-key",
    ];
    for kw in keywords {
        assert_round_trip(kw);
    }
}

#[test]
fn round_trip_nullable() {
    assert_round_trip("?int");
    assert_round_trip("?string");
    assert_round_trip("?Foo");
}

#[test]
fn round_trip_union() {
    // mago Display uses spaced unions (`int | string`); we prefer
    // the PHP convention (`int|string`).
    assert_round_trip_expected("int|string", "int|string");
    assert_round_trip_expected("int|string|null", "int|string|null");
    assert_round_trip_expected("Foo|Bar|null", "Foo|Bar|null");
    assert_round_trip_expected("int|null", "int|null");
}

#[test]
fn round_trip_intersection() {
    // mago Display uses spaced intersections (`Countable & Traversable`);
    // we prefer the PHP convention (`Countable&Traversable`).
    assert_round_trip_expected("Countable&Traversable", "Countable&Traversable");
}

#[test]
fn round_trip_generics() {
    assert_round_trip("array<int, string>");
    assert_round_trip("array<string>");
    assert_round_trip("Collection<int, User>");
    assert_round_trip("list<int>");
    assert_round_trip("non-empty-list<string>");
    assert_round_trip("non-empty-array<string>");
}

#[test]
fn parse_generic_with_covariant_this() {
    // Laravel's relation annotations use `covariant $this` in generic args, e.g.
    // `BelongsTo<Category, covariant $this>`.  The parser should
    // still extract the base class name (`BelongsTo`) so that
    // member lookup works on the relationship class.
    let ty = PhpType::parse("BelongsTo<Category, covariant $this>");
    let base = ty.base_name();
    assert_eq!(
        base,
        Some("BelongsTo"),
        "base_name should be 'BelongsTo' even with 'covariant $this' arg, got: {:?} from {:?}",
        base,
        ty,
    );
}

#[test]
fn parse_generic_with_covariant_preserves_structure() {
    // The full Generic structure should be preserved after stripping.
    let ty = PhpType::parse("HasMany<Post, covariant $this>");
    match &ty.kind() {
        TypeKind::Generic(g) => {
            let (name, args) = (&g.name, &g.args);
            assert_eq!(name, "HasMany");
            assert_eq!(args.len(), 2);
            assert_eq!(args[0].to_string(), "Post");
            assert_eq!(args[1].to_string(), "$this");
        }
        other => panic!("expected Generic, got: {:?}", other),
    }
}

#[test]
fn parse_generic_with_contravariant() {
    let ty = PhpType::parse("Comparator<contravariant T>");
    assert_eq!(
        ty.base_name(),
        Some("Comparator"),
        "base_name should work with contravariant annotation",
    );
    match &ty.kind() {
        TypeKind::Generic(g) => {
            let args = &g.args;
            assert_eq!(args.len(), 1);
            assert_eq!(args[0].to_string(), "T");
        }
        other => panic!("expected Generic, got: {:?}", other),
    }
}

#[test]
fn parse_generic_with_covariant_fqn() {
    // Fully-qualified relationship type with covariant $this.
    let ty = PhpType::parse(
        "Illuminate\\Database\\Eloquent\\Relations\\BelongsTo<Category, covariant $this>",
    );
    assert_eq!(
        ty.base_name(),
        Some("Illuminate\\Database\\Eloquent\\Relations\\BelongsTo"),
    );
}

#[test]
fn parse_generic_with_multiple_covariant_args() {
    let ty = PhpType::parse("Map<covariant TKey, covariant TValue>");
    match &ty.kind() {
        TypeKind::Generic(g) => {
            let (name, args) = (&g.name, &g.args);
            assert_eq!(name, "Map");
            assert_eq!(args.len(), 2);
            assert_eq!(args[0].to_string(), "TKey");
            assert_eq!(args[1].to_string(), "TValue");
        }
        other => panic!("expected Generic, got: {:?}", other),
    }
}

#[test]
fn parse_no_false_strip_of_covariant_class_name() {
    // A class named `covariant` (unlikely but possible) should not
    // be stripped when it is NOT inside a generic parameter position.
    // It appears at the top level, not after `<` or `,`.
    let ty = PhpType::parse("covariant");
    // mago may or may not parse this as a Named type; the key is
    // that stripping should NOT remove it since it's not after < or ,.
    assert_ne!(ty.to_string(), "", "should not produce empty string");
}

#[test]
fn parse_generic_without_covariant_unchanged() {
    // Normal generics without variance annotations should be unaffected.
    let ty = PhpType::parse("Collection<int, User>");
    match &ty.kind() {
        TypeKind::Generic(g) => {
            let (name, args) = (&g.name, &g.args);
            assert_eq!(name, "Collection");
            assert_eq!(args.len(), 2);
        }
        other => panic!("expected Generic, got: {:?}", other),
    }
}

#[test]
fn parse_covariant_array_shape_in_generic() {
    // `covariant array{...}` inside a generic — the array shape
    // should still parse after stripping the variance keyword.
    let ty = PhpType::parse(
        "Collection<int, covariant array{customer: Customer, contact: Contact|null}>",
    );
    assert_eq!(ty.base_name(), Some("Collection"));
    match &ty.kind() {
        TypeKind::Generic(g) => {
            let args = &g.args;
            assert_eq!(args.len(), 2);
            // The second arg should be an array shape, not Raw.
            assert!(
                matches!(&args[1].kind(), TypeKind::ArrayShape(..)),
                "second arg should be ArrayShape after stripping covariant, got: {:?}",
                args[1],
            );
        }
        other => panic!("expected Generic, got: {:?}", other),
    }
}

#[test]
fn round_trip_class_references() {
    assert_round_trip("Foo\\Bar");
    assert_round_trip("\\Foo\\Bar");
}

#[test]
fn round_trip_shapes() {
    assert_round_trip("array{name: string, age: int}");
    assert_round_trip("array{0: string, 1: int}");
    assert_round_trip("array{name?: string}");
    assert_round_trip("object{name: string}");
}

#[test]
fn round_trip_callables() {
    assert_round_trip("callable(int, string): bool");
    assert_round_trip("Closure(int): void");
    assert_round_trip("Closure(int, string): void");
    assert_round_trip("callable(): void");
}

#[test]
fn callable_variadic_parameter_spellings() {
    assert_round_trip("callable(mixed...): T");
    // Psalm writes the ellipsis ahead of the type.
    assert_round_trip_expected("callable(...mixed): T", "callable(mixed...): T");
    assert_round_trip_expected("callable(int, ...string): T", "callable(int, string...): T");
    assert_round_trip_expected(
        "Closure(... array<int, string> $rest): void",
        "Closure(array<int, string>...): void",
    );
}

#[test]
fn callable_own_template_list() {
    // The PHPDoc grammar has no template list on a callable, so these are
    // checked against what we display rather than against mago.
    for input in [
        "Closure<TRet of mixed>(TRet): TRet",
        "callable<T, U of Foo<int, string>>(T, U): (T|U)",
        "Closure<A of mixed>(A): (Closure<B of mixed>(B): (A|B))",
        "list<Closure<T>(T): T>",
    ] {
        assert_round_trip_expected(input, input);
    }
    assert_round_trip_expected(
        "\\Closure<T of int>(T $val): T",
        "\\Closure<T of int>(T): T",
    );
    assert_round_trip_expected(
        "callable<TRet of mixed>(TRet $val): TRet",
        "callable<TRet of mixed>(TRet): TRet",
    );
    // A generic `Closure` without a signature after it is not a template
    // list.
    assert_round_trip("Closure<int>");

    let ty = PhpType::parse("Closure<T of Foo>(T): T");
    let TypeKind::Callable(c) = ty.kind() else {
        panic!("expected a callable, got {ty:?}");
    };
    assert_eq!(c.templates.len(), 1);
    // Inside the signature the name is the template, not a class.
    assert!(
        c.return_type
            .as_ref()
            .unwrap()
            .as_template_param()
            .is_some()
    );
    let resolved = ty.resolve_names(&|name| match name {
        "Closure" => name.to_string(),
        _ => format!("App\\{name}"),
    });
    assert_eq!(resolved.to_string(), "Closure<T of App\\Foo>(T): T");
}

#[test]
fn callable_return_suffix_binds_to_return_type() {
    for (input, expected) in [
        (
            "(callable(string):string[])|null",
            "(callable(string): array<string>)|null",
        ),
        ("callable(): string[][]", "callable(): array<array<string>>"),
        ("Closure(int): string[]", "Closure(int): array<string>"),
        (r"\Closure(int): string[]", r"\Closure(int): array<string>"),
        ("pure-callable(): string[]", "callable(): array<string>"),
        ("pure-closure(): string[]", r"\Closure(): array<string>"),
        (
            "callable(): (string|int)[]",
            "callable(): array<string|int>",
        ),
        (
            "callable(): callable(): string[][]",
            "callable(): callable(): array<array<string>>",
        ),
        (
            "callable(): (callable(): string)[]",
            "callable(): array<callable(): string>",
        ),
        (
            "array{cb: callable(string[]): string[]}",
            "array{cb: callable(array<string>): array<string>}",
        ),
        (
            "callable(callable(int): string[]): bool",
            "callable(callable(int): array<string>): bool",
        ),
        (
            "callable(string=, int...): string[]",
            "callable(string=, int...): array<string>",
        ),
        ("callable(...): string[]", "callable(...): array<string>"),
    ] {
        assert_eq!(
            PhpType::parse(input).to_string(),
            PhpType::parse(expected).to_string(),
            "{input}"
        );
    }
}

#[test]
fn callable_return_suffix_preserves_index_access_order() {
    for (input, expected) in [
        ("callable(): T[K]", "callable(): (T[K])"),
        ("callable(): T[K][]", "callable(): array<T[K]>"),
        ("callable(): T[][K]", "callable(): (array<T>[K])"),
        ("callable(): T[K][V]", "callable(): (T[K][V])"),
    ] {
        assert_eq!(
            PhpType::parse(input).to_string(),
            PhpType::parse(expected).to_string(),
            "{input}"
        );
    }
    assert_eq!(
        PhpType::parse("(callable(): T)[K]"),
        PhpType::index_access(PhpType::parse("callable(): T"), PhpType::named(atom("K")))
    );
}

#[test]
fn callable_return_suffix_respects_parentheses_and_missing_return_types() {
    for (input, expected) in [
        ("(callable(): string)[]", "array<callable(): string>"),
        (
            "(callable(): string[])[][]",
            "array<array<callable(): array<string>>>",
        ),
        (
            "(callable(): string[]|null)[]",
            "array<(callable(): array<string>)|null>",
        ),
        ("callable[]", "array<callable>"),
        ("callable()[]", "array<callable()>"),
        ("Closure[]", "array<Closure>"),
        ("callable(): callable[]", "callable(): array<callable>"),
    ] {
        assert_eq!(
            PhpType::parse(input).to_string(),
            PhpType::parse(expected).to_string(),
            "{input}"
        );
    }
}

#[test]
fn round_trip_class_string() {
    assert_round_trip("class-string<Foo>");
    assert_round_trip("class-string");
}

#[test]
fn round_trip_interface_string() {
    assert_round_trip("interface-string<Foo>");
}

#[test]
fn round_trip_key_of_value_of() {
    assert_round_trip("key-of<T>");
    assert_round_trip("value-of<T>");
}

#[test]
fn round_trip_int_range() {
    // Mago's `Display` renders a range with `..` (`int<0..100>`); the
    // comma spelling is the one PHPStan and Psalm document and the one
    // developers write, so ours is compared against itself here.
    assert_round_trip_expected("int<0, 100>", "int<0, 100>");
    assert_round_trip_expected("int<min, max>", "int<min, max>");
    assert_round_trip_expected("int<0, max>", "int<0, max>");
}

#[test]
fn round_trip_slice() {
    // `Foo[]` is parsed as `PhpType::array_of(Foo)` which displays as `array<Foo>`.
    assert_round_trip_expected("Foo[]", "array<Foo>");
}

#[test]
fn round_trip_literals() {
    assert_round_trip("42");
    assert_round_trip("'foo'");
}

#[test]
fn round_trip_conditional() {
    assert_round_trip("$this is string ? int : float");
}

#[test]
fn round_trip_member_reference() {
    assert_round_trip("Foo::BAR");
    assert_round_trip("Foo::*");
}

#[test]
fn parse_generic_with_star_wildcard() {
    let ty = PhpType::parse("Relation<TRelatedModel, *, *>");
    match &ty.kind() {
        TypeKind::Generic(g) => {
            let (name, args) = (&g.name, &g.args);
            assert_eq!(name, "Relation");
            assert_eq!(args.len(), 3);
            assert_eq!(args[0], PhpType::named(atom("TRelatedModel")));
            assert_eq!(args[1], PhpType::mixed());
            assert_eq!(args[2], PhpType::mixed());
        }
        other => panic!("Expected Generic, got {:?}", other),
    }
}

#[test]
fn parse_generic_with_star_wildcard_union() {
    // `Relation<TRelatedModel, *, *>|string` should parse as a union
    let ty = PhpType::parse("Relation<TRelatedModel, *, *>|string");
    match &ty.kind() {
        TypeKind::Union(members) => {
            assert_eq!(members.len(), 2);
            match &members[0].kind() {
                TypeKind::Generic(g) => {
                    let (name, args) = (&g.name, &g.args);
                    assert_eq!(name, "Relation");
                    assert_eq!(args.len(), 3);
                }
                other => panic!("Expected Generic, got {:?}", other),
            }
            assert_eq!(members[1], PhpType::string());
        }
        other => panic!("Expected Union, got {:?}", other),
    }
}

#[test]
fn parse_benevolent_unwraps_to_inner_union() {
    // PHPStan's `__benevolent<T>` wrapper parses as its inner type.
    let ty = PhpType::parse("__benevolent<Loop|null>");
    match &ty.kind() {
        TypeKind::Union(members) => {
            assert_eq!(members.len(), 2);
            assert_eq!(members[0], PhpType::named(atom("Loop")));
            assert_eq!(members[1], PhpType::null());
        }
        other => panic!("Expected Union, got {:?}", other),
    }
}

#[test]
fn parse_benevolent_unwraps_single_class() {
    let ty = PhpType::parse("__benevolent<Foo>");
    assert_eq!(ty, PhpType::named(atom("Foo")));
}

#[test]
fn parse_benevolent_nested_in_generic() {
    let ty = PhpType::parse("array<int, __benevolent<string|false>>");
    match &ty.kind() {
        TypeKind::Generic(g) => {
            let (name, args) = (&g.name, &g.args);
            assert_eq!(name, "array");
            assert_eq!(args.len(), 2);
            match &args[1].kind() {
                TypeKind::Union(members) => {
                    assert_eq!(members.len(), 2);
                    assert_eq!(members[0], PhpType::string());
                    assert_eq!(members[1], PhpType::named(atom("false")));
                }
                other => panic!("Expected Union, got {:?}", other),
            }
        }
        other => panic!("Expected Generic, got {:?}", other),
    }
}

#[test]
fn parse_generic_star_does_not_mangle_member_reference() {
    // `Foo::*` is a member reference, not a generic wildcard
    assert_round_trip("Foo::*");
}

#[test]
fn parse_generic_star_does_not_mangle_constant_pattern() {
    // `int-mask-of<self::FOO_*>` — the `*` is part of a constant
    // pattern, not a bivariant wildcard, so it must survive parsing.
    assert_round_trip("int-mask-of<self::FOO_*>");
}

#[test]
fn int_mask_of_literal_flags_is_expanded() {
    assert_eq!(PhpType::parse("int-mask<1, 2>").to_string(), "int<0, 3>");
    assert_eq!(PhpType::parse("int-mask-of<1|4>").to_string(), "0|1|4|5");
    // Past 128 values the mask is the range it spans.
    assert_eq!(
        PhpType::parse("int-mask<1, 4, 16, 64, 256, 1024, 4096, 16384>").to_string(),
        "int<0, 21845>"
    );
    assert_eq!(PhpType::parse("int-mask<1, 'a'>").to_string(), "int");
}

#[test]
fn parse_generic_star_with_spaces() {
    // Spaces around the `*` wildcard
    let ty = PhpType::parse("BelongsTo< * , * >");
    match &ty.kind() {
        TypeKind::Generic(g) => {
            let (name, args) = (&g.name, &g.args);
            assert_eq!(name, "BelongsTo");
            assert_eq!(args.len(), 2);
            assert_eq!(args[0], PhpType::mixed());
            assert_eq!(args[1], PhpType::mixed());
        }
        other => panic!("Expected Generic, got {:?}", other),
    }
}

#[test]
fn parse_generic_star_preserves_multibyte() {
    // A multibyte character alongside a bivariant wildcard must survive
    // intact (not be mangled byte-by-byte).
    assert_round_trip_expected("Map<Café, *>", "Map<Café, mixed>");
}

#[test]
fn variance_annotations_are_parsed_and_discarded() {
    // `covariant` / `contravariant` in a generic argument position carry
    // no meaning for our type model, so they are dropped, leaving the
    // annotated type behind (multibyte names intact).
    let ty = PhpType::parse("Map<café, covariant Naïve>");
    match &ty.kind() {
        TypeKind::Generic(g) => {
            assert_eq!(g.name, "Map");
            assert_eq!(g.args.len(), 2);
            assert_eq!(g.args[0].to_string(), "café");
            assert_eq!(g.args[1].to_string(), "Naïve");
        }
        other => panic!("Expected Generic, got {:?}", other),
    }
}

#[test]
fn parse_generic_wildcard_becomes_mixed() {
    assert_round_trip_expected(
        "Relation<TRelatedModel, *, *>",
        "Relation<TRelatedModel, mixed, mixed>",
    );
}

#[test]
fn parse_generic_star_keeps_member_wildcard() {
    // `self::*` is a member reference wildcard, not a bivariant `*`.
    assert_round_trip("Voter<self::*>");
}

#[test]
fn parse_empty_returns_raw() {
    assert_eq!(PhpType::parse(""), PhpType::untyped());
}

#[test]
fn parse_garbage_returns_raw() {
    let php_type = PhpType::parse("|||");
    assert!(matches!(php_type.kind(), TypeKind::Raw(_)));
}

#[test]
fn union_is_flattened() {
    let ty = PhpType::parse("int|string|null");
    match ty.kind() {
        TypeKind::Union(members) => {
            assert_eq!(members.len(), 3);
            assert_eq!(members[0], PhpType::int());
            assert_eq!(members[1], PhpType::string());
            assert_eq!(members[2], PhpType::null());
        }
        other => panic!("Expected Union, got {other:?}"),
    }
}

#[test]
fn intersection_is_flattened() {
    let ty = PhpType::parse("A&B&C");
    match ty.kind() {
        TypeKind::Intersection(members) => {
            assert_eq!(members.len(), 3);
            assert_eq!(members[0], PhpType::named(atom("A")));
            assert_eq!(members[1], PhpType::named(atom("B")));
            assert_eq!(members[2], PhpType::named(atom("C")));
        }
        other => panic!("Expected Intersection, got {other:?}"),
    }
}

#[test]
fn generic_with_params() {
    let ty = PhpType::parse("array<int, string>");
    match ty.kind() {
        TypeKind::Generic(g) => {
            let (name, args) = (&g.name, &g.args);
            assert_eq!(name, "array");
            assert_eq!(args.len(), 2);
            assert_eq!(args[0], PhpType::int());
            assert_eq!(args[1], PhpType::string());
        }
        other => panic!("Expected Generic, got {other:?}"),
    }
}

#[test]
fn class_string_with_param() {
    let ty = PhpType::parse("class-string<Foo>");
    match ty.kind() {
        TypeKind::ClassString(Some(inner)) => {
            assert_eq!(*inner, PhpType::named(atom("Foo")));
        }
        other => panic!("Expected ClassString(Some), got {other:?}"),
    }
}

#[test]
fn accepts_null_recognises_null_forms() {
    assert!(PhpType::parse("?int").accepts_null());
    assert!(PhpType::parse("int|null").accepts_null());
    assert!(PhpType::null().accepts_null());
    assert!(PhpType::mixed().accepts_null());
    assert!(!PhpType::int().accepts_null());
    assert!(!PhpType::parse("int|string").accepts_null());
}

#[test]
fn or_null_adds_null_and_is_idempotent() {
    assert_eq!(PhpType::int().or_null(), PhpType::parse("?int"));
    // Already nullable → unchanged.
    let nullable = PhpType::parse("?int");
    assert_eq!(nullable.clone().or_null(), nullable);
    // A union gains a null member rather than a nested wrapper.
    match PhpType::parse("int|string").or_null().kind() {
        TypeKind::Union(members) => {
            assert!(members.iter().any(|m| m.is_null()));
            assert_eq!(members.len(), 3);
        }
        other => panic!("Expected Union, got {other:?}"),
    }
}

#[test]
fn nullable_structure() {
    let ty = PhpType::parse("?int");
    match ty.kind() {
        TypeKind::Nullable(inner) => {
            assert_eq!(*inner, PhpType::int());
        }
        other => panic!("Expected Nullable, got {other:?}"),
    }
}

#[test]
fn callable_structure() {
    let ty = PhpType::parse("callable(int, string): bool");
    match ty.kind() {
        TypeKind::Callable(c) => {
            assert_eq!(c.kind, "callable");
            assert_eq!(c.params.len(), 2);
            assert_eq!(c.params[0].type_hint, PhpType::int());
            assert_eq!(c.params[1].type_hint, PhpType::string());
            assert_eq!(c.return_type, Some(PhpType::bool()));
        }
        other => panic!("Expected Callable, got {other:?}"),
    }
}

#[test]
fn shape_structure() {
    let ty = PhpType::parse("array{name: string, age?: int}");
    match ty.kind() {
        TypeKind::ArrayShape(entries, _) => {
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].key, Some("name".to_owned()));
            assert_eq!(entries[0].value_type, PhpType::string());
            assert!(!entries[0].optional);
            assert_eq!(entries[1].key, Some("age".to_owned()));
            assert_eq!(entries[1].value_type, PhpType::int());
            assert!(entries[1].optional);
        }
        other => panic!("Expected ArrayShape, got {other:?}"),
    }
}

#[test]
fn shape_value_type_named_key() {
    let ty = PhpType::parse("array{name: string, user: User}");
    assert_eq!(
        ty.shape_value_type("user"),
        Some(&PhpType::named(atom("User")))
    );
    assert_eq!(ty.shape_value_type("name"), Some(&PhpType::string()));
    assert_eq!(ty.shape_value_type("missing"), None);
}

#[test]
fn shape_value_type_positional() {
    let ty = PhpType::parse("array{User, Address}");
    assert_eq!(
        ty.shape_value_type("0"),
        Some(&PhpType::named(atom("User")))
    );
    assert_eq!(
        ty.shape_value_type("1"),
        Some(&PhpType::named(atom("Address")))
    );
    assert_eq!(ty.shape_value_type("2"), None);
}

#[test]
fn shape_value_type_explicit_numeric_key() {
    let ty = PhpType::parse("array{0: User, 1: Address}");
    assert_eq!(
        ty.shape_value_type("0"),
        Some(&PhpType::named(atom("User")))
    );
    assert_eq!(
        ty.shape_value_type("1"),
        Some(&PhpType::named(atom("Address")))
    );
}

#[test]
fn iterable_key_type_normalizes_explicit_numeric_shape_keys() {
    assert_eq!(
        PhpType::parse("array{0: User}")
            .iterable_key_type()
            .unwrap(),
        PhpType::int()
    );
    assert_eq!(
        PhpType::parse("array{0: User, name: string}")
            .iterable_key_type()
            .unwrap()
            .to_string(),
        "int|string"
    );
    assert_eq!(
        PhpType::parse("array{'0': User}")
            .iterable_key_type()
            .unwrap(),
        PhpType::int()
    );
    assert_eq!(
        PhpType::parse("array{'08': User}")
            .iterable_key_type()
            .unwrap(),
        PhpType::string()
    );
    // A quoted key is decoded the way PHP decodes the literal: `"\x38"` is
    // the string `8`, which PHP stores as the integer key `8`, while the
    // single-quoted spelling of the same characters decodes nothing and
    // stays a string key.
    assert_eq!(
        PhpType::parse(r#"array{"\x38": User}"#)
            .iterable_key_type()
            .unwrap(),
        PhpType::int()
    );
    assert_eq!(
        PhpType::parse(r#"array{'\x38': User}"#)
            .iterable_key_type()
            .unwrap(),
        PhpType::string()
    );
    assert_eq!(
        PhpType::parse(r#"array{'~\n~': string, '~\r~': string}"#)
            .iterable_key_type()
            .unwrap(),
        PhpType::string()
    );
}

/// A quoted shape key survives being displayed and parsed again: the
/// escapes the display writes are the ones PHP reads back.
#[test]
fn shape_keys_round_trip_through_their_display_form() {
    for key in [r"~\n~", "a'b", "a\"b", "with space", "\n", "\t"] {
        let shape = PhpType::array_shape(vec![ShapeEntry {
            key: Some(key.to_string()),
            value_type: PhpType::string(),
            optional: false,
        }]);
        let reparsed = PhpType::parse(&shape.to_string());
        assert_eq!(
            reparsed.shape_entries().and_then(|e| e[0].key.as_deref()),
            Some(key),
            "{}",
            shape
        );
    }
}

#[test]
fn iterable_key_type_makes_implicit_int_keys_explicit() {
    for spelling in ["array<User>", "non-empty-array<User>", "User[]"] {
        assert_eq!(
            PhpType::parse(spelling).iterable_key_type().unwrap(),
            PhpType::int(),
            "{spelling}"
        );
    }
    // A list's keys count up from zero.
    for spelling in ["list<User>", "non-empty-list<User>"] {
        assert_eq!(
            PhpType::parse(spelling).iterable_key_type().unwrap(),
            PhpType::int_range("0", "max"),
            "{spelling}"
        );
    }
    // A bare `array` names no key domain at all.
    assert_eq!(PhpType::parse("array").iterable_key_type(), None);
}

#[test]
fn iterable_key_type_keeps_object_shape_keys_as_strings() {
    for shape in [r#"object{'0': User}"#, r#"object{"\x38": User}"#] {
        assert_eq!(
            PhpType::parse(shape).iterable_key_type().unwrap(),
            PhpType::string(),
            "{shape}"
        );
    }
}

#[test]
fn iterable_key_type_preserves_unknown_class_constant_key_domain() {
    assert_eq!(
        PhpType::parse("array{Foo::BAR: User}")
            .iterable_key_type()
            .unwrap()
            .to_string(),
        "int|string"
    );
}

#[test]
fn class_name_shape_key_round_trips_as_a_class_string_key() {
    let ty = PhpType::parse("array{Foo\\Bar::class: int}");
    assert_eq!(ty.to_string(), "array{Foo\\Bar::class: int}");
    assert_eq!(
        ty.iterable_key_type().unwrap().to_string(),
        "class-string<Foo\\Bar>"
    );
    let resolved = PhpType::parse("array{Bar::class: int, Bar::BAZ: int, self::QUX: int}")
        .resolve_names(&|name| format!("App\\{name}"));
    assert_eq!(
        resolved.to_string(),
        "array{App\\Bar::class: int, App\\Bar::BAZ: int, self::QUX: int}"
    );
}

#[test]
fn class_name_literal_reads_as_its_class_string() {
    let exact = PhpType::class_name_literal(atom("Foo"));
    let class_string = PhpType::class_string(Some(PhpType::named(atom("Foo"))));
    assert_eq!(exact.as_class_name_literal(), Some("Foo"));
    assert_eq!(exact.to_string(), "'Foo'");
    assert_eq!(exact.as_literal(), Some(&LiteralValue::string_value("Foo")));
    assert!(matches!(exact.kind(), TypeKind::ClassString(_)));
    // Beside the wider class-string it is one of, it adds nothing.
    let union = PhpType::union(vec![exact.clone(), class_string.clone()]);
    assert_eq!(union, class_string);
    assert!(!exact.equivalent(&class_string));
    // It is the one string its name spells, and no other class's name.
    let spelled = PhpType::literal_string_value("Foo");
    assert!(exact.is_subtype_of(&spelled));
    assert!(spelled.is_subtype_of(&exact));
    assert!(exact.is_subtype_of(&PhpType::string()));
    assert!(exact.is_subtype_of(&class_string));
    assert!(!PhpType::class_name_literal(atom("Bar")).is_subtype_of(&exact));
    assert!(!class_string.is_subtype_of(&exact));
}

#[test]
fn enum_case_reads_as_its_enum() {
    let hearts = PhpType::enum_case(atom("App\\Suit"), atom("Hearts"));
    let suit = PhpType::named(atom("App\\Suit"));
    assert_eq!(hearts.as_enum_case(), Some(("App\\Suit", "Hearts")));
    assert_eq!(hearts.to_string(), "App\\Suit::Hearts");
    assert_eq!(hearts.shorten().to_string(), "Suit::Hearts");
    assert!(matches!(hearts.kind(), TypeKind::Named(name) if *name == "App\\Suit"));
    assert_eq!(hearts.enum_cases_as_enums(), suit);
}

#[test]
fn enum_case_is_a_subtype_of_its_enum_and_of_no_other_case() {
    let hearts = PhpType::enum_case(atom("Suit"), atom("Hearts"));
    let spades = PhpType::enum_case(atom("Suit"), atom("Spades"));
    let suit = PhpType::named(atom("Suit"));
    assert!(hearts.is_subtype_of(&suit));
    assert!(hearts.is_subtype_of(&hearts));
    assert!(!hearts.is_subtype_of(&spades));
    assert!(!suit.is_subtype_of(&hearts));
    let either = PhpType::union(vec![hearts.clone(), spades.clone()]);
    assert!(hearts.is_subtype_of(&either));
    assert!(either.is_subtype_of(&suit));
    assert!(!suit.is_subtype_of(&either));
    assert!(hearts.is_subset_of(&suit));
    assert!(!hearts.equivalent(&spades));
}

#[test]
fn enum_cases_stay_apart_in_a_union_until_their_enum_joins_it() {
    let hearts = PhpType::enum_case(atom("Suit"), atom("Hearts"));
    let spades = PhpType::enum_case(atom("Suit"), atom("Spades"));
    let suit = PhpType::named(atom("Suit"));
    let either = PhpType::union(vec![hearts.clone(), spades.clone(), hearts.clone()]);
    assert_eq!(either.to_string(), "Suit::Hearts|Suit::Spades");
    assert_eq!(either.simplified().to_string(), "Suit::Hearts|Suit::Spades");
    let with_enum = PhpType::union(vec![hearts, suit.clone(), spades]);
    assert_eq!(with_enum, suit);
}

#[test]
fn class_string_of_an_enum_case_names_the_enum() {
    let hearts = PhpType::enum_case(atom("Suit"), atom("Hearts"));
    assert_eq!(
        PhpType::class_string(Some(hearts)).to_string(),
        "class-string<Suit>"
    );
}

#[test]
fn shape_value_type_nullable() {
    let ty = PhpType::parse("?array{name: string}");
    assert_eq!(ty.shape_value_type("name"), Some(&PhpType::string()));
}

#[test]
fn shape_value_type_union_of_shapes() {
    // Union where only one member has the key (conditional shape addition).
    let ty = PhpType::parse("array{name: string}|array{name: string, config: Config}");
    assert_eq!(
        ty.shape_value_type("config"),
        Some(&PhpType::named(atom("Config")))
    );
    // Key present in both members returns the first match.
    assert_eq!(ty.shape_value_type("name"), Some(&PhpType::string()));
    // Key absent from all members.
    assert_eq!(ty.shape_value_type("missing"), None);
}

#[test]
fn shape_value_type_non_shape_returns_none() {
    assert_eq!(
        PhpType::parse("array<int, User>").shape_value_type("0"),
        None
    );
    assert_eq!(PhpType::parse("string").shape_value_type("0"), None);
}

#[test]
fn shape_entries_array() {
    let ty = PhpType::parse("array{name: string, age?: int}");
    let entries = ty.shape_entries().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].key, Some("name".to_owned()));
    assert!(!entries[0].optional);
    assert_eq!(entries[1].key, Some("age".to_owned()));
    assert!(entries[1].optional);
}

#[test]
fn shape_entries_object() {
    let ty = PhpType::parse("object{foo: int}");
    let entries = ty.shape_entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].key, Some("foo".to_owned()));
}

#[test]
fn unsealed_shape_round_trips() {
    for spelling in [
        "array{name: string, ...<string, int>}",
        "list{string, ...<int>}",
        "array{name: string, ...}",
        "list{string, ...}",
    ] {
        assert_eq!(PhpType::parse(spelling).to_string(), spelling);
    }
    assert_eq!(
        PhpType::parse("array{name: string, ...<int>}").to_string(),
        "array{name: string, ...<array-key, int>}"
    );
}

#[test]
fn unsealed_shape_reads_as_the_array_it_widens_to() {
    let ty = PhpType::parse("array{name: string, ...<int, User>}");
    // Code that does not ask about the tail sees an array of both.
    assert_eq!(
        ty.iterable_element_type().unwrap().to_string(),
        "string|User"
    );
    assert_eq!(ty.iterable_key_type().unwrap().to_string(), "string|int");
    assert!(ty.shape_entries().is_none());
    // An offset read of a listed key, and key completion, see the entry.
    assert_eq!(ty.shape_value_type("name").unwrap().to_string(), "string");
    assert_eq!(ty.known_shape_entries().unwrap().len(), 1);
    assert!(!ty.equivalent(&PhpType::parse("non-empty-array<string|int, string|User>")));
}

#[test]
fn unsealed_shape_without_entries_is_the_plain_array() {
    let ty = PhpType::parse("array{...<string, int>}");
    assert!(ty.as_unsealed_shape().is_none());
    assert_eq!(ty.to_string(), "array<string, int>");
}

#[test]
fn recursive_type_round_trips() {
    for spelling in [
        "__recursive<array{value: int, next: __recursion|null}>",
        "__recursive<array<string, string|__recursion>>",
        "__recursive<array{value: 'leaf'|__recursion, tree: __recursive<array<string, string|__recursion>>}>",
        "__recursive<array{inner: __recursive<array{up: __recursion<2>|null, next: __recursion|null}>}>",
    ] {
        let ty = PhpType::parse(spelling);
        assert!(ty.as_recursive().is_some(), "{spelling} parses as {ty:?}");
        assert_eq!(ty.to_string(), spelling);
    }
}

#[test]
fn recursive_type_without_a_reference_is_its_body() {
    let ty = PhpType::parse("__recursive<array{value: int}>");
    assert!(ty.as_recursive().is_none());
    assert_eq!(ty.to_string(), "array{value: int}");
}

#[test]
fn recursive_type_referring_to_itself_outside_an_array_describes_nothing_of_its_own() {
    assert_eq!(
        PhpType::parse("__recursive<int|__recursion>").to_string(),
        "mixed"
    );
}

#[test]
fn recursive_type_reads_as_a_finite_type_and_unfolds_one_level() {
    let ty = PhpType::parse("__recursive<array{value: int, next: __recursion|null}>");
    // Code that does not unfold it sees what the references are.
    assert_eq!(
        ty.shape_value_type("next").unwrap().to_string(),
        "array|null"
    );
    assert!(ty.is_array_like());
    assert_eq!(
        ty.unfold_recursive().to_string(),
        "array{value: int, next: __recursive<array{value: int, next: __recursion|null}>|null}"
    );
    assert_eq!(
        ty.iterable_element_type().unwrap().to_string(),
        "int|__recursive<array{value: int, next: __recursion|null}>|null"
    );
}

#[test]
fn recursive_type_unfolds_through_the_recursive_types_in_its_body() {
    let ty = PhpType::parse(
        "__recursive<array{inner: __recursive<array{up: __recursion<2>|null, next: __recursion|null}>}>",
    );
    let unfolded = ty.unfold_recursive();
    let inner = unfolded.shape_value_type("inner").unwrap();
    assert!(inner.as_recursive().is_some());
    // The inner type refers to the outer one by its spelling now.
    assert_eq!(
        inner.unfold_recursive().shape_value_type("up").unwrap(),
        &PhpType::union(vec![ty.clone(), PhpType::null()])
    );
}

#[test]
fn recursive_type_is_a_subtype_of_its_unfolding_and_back() {
    let ty = PhpType::parse("__recursive<array{value: int, next: __recursion|null}>");
    let unfolded = ty.unfold_recursive();
    assert!(ty.is_subtype_of(&unfolded));
    assert!(unfolded.is_subtype_of(&ty));
    assert!(ty.equivalent(&unfolded));
    // Lists of any finite length are in it, a list that ends in anything
    // but `null` is not.
    let two = PhpType::parse("array{value: int, next: array{value: int, next: null}}");
    assert!(two.is_subtype_of(&ty));
    let broken = PhpType::parse("array{value: int, next: array{value: int, next: 'end'}}");
    assert!(!broken.is_subtype_of(&ty));
    assert!(!ty.is_subtype_of(&two));
    // The same recursion over a wider value holds it.
    let wider = PhpType::parse("__recursive<array{value: int|string, next: __recursion|null}>");
    assert!(ty.is_subtype_of(&wider));
    assert!(!wider.is_subtype_of(&ty));
}

#[test]
fn recursive_type_is_not_deduplicated_with_what_it_reads_as() {
    let ty = PhpType::parse("__recursive<array{value: int, next: __recursion|null}>");
    let widened = PhpType::parse("array{value: int, next: array|null}");
    assert_eq!(
        PhpType::union(vec![ty.clone(), widened.clone()])
            .union_members()
            .len(),
        2
    );
    // Its own unfolding holds nothing more, so the union is the type.
    assert_eq!(PhpType::union(vec![ty.clone(), ty.unfold_recursive()]), ty);
}

#[test]
fn value_nested_in_itself_folds_into_a_recursive_type() {
    let before = PhpType::parse("null|array{value: int, next: null}");
    let now = PhpType::parse("null|array{value: int, next: null|array{value: int, next: null}}");
    let folded = now
        .fold_loop_nesting(&before, &PhpType::null())
        .expect("the value nests the one before it");
    assert_eq!(
        folded.to_string(),
        "null|__recursive<array{value: int, next: null|__recursion}>"
    );
    // The type written out one level is what the next pass leaves, which
    // the type already holds.
    let recursive = PhpType::parse("__recursive<array{value: int, next: null|__recursion}>");
    let next = PhpType::union(vec![PhpType::null(), recursive.unfold_recursive()]);
    assert_eq!(
        next.fold_loop_nesting(&folded, &PhpType::null()),
        Some(folded.clone())
    );
    // Where the loop ends, the type written out stays as it is.
    assert_eq!(next.fold_loop_exit(&folded, &PhpType::null()), None);
}

#[test]
fn value_holding_part_of_the_one_before_is_not_folded() {
    let before = PhpType::parse("null|array{value: int, previous: null}");
    let now = PhpType::parse("null|array{value: int, previous: int|null}");
    assert_eq!(now.fold_loop_nesting(&before, &PhpType::null()), None);
}

#[test]
fn value_the_loop_was_entered_with_is_where_the_nesting_ends() {
    // `$node = ['end' => true]` before the loop.
    let entered = PhpType::parse("array{end: true}");
    let before = PhpType::parse("array{end: true}|array{value: int, next: array{end: true}}");
    let now = PhpType::parse(
        "array{end: true}|array{value: int, next: array{end: true}|array{value: int, next: array{end: true}}}",
    );
    let folded = now
        .fold_loop_nesting(&before, &entered)
        .expect("the value nests the one before it");
    assert_eq!(
        folded.to_string(),
        "array{end: true}|__recursive<array{value: int, next: array{end: true}|__recursion}>"
    );
}

#[test]
fn entry_nested_in_itself_folds_entry_by_entry() {
    // `$list['head'] = ['next' => $list['head']]`.
    let entered = PhpType::parse("array{count: 0, head: null}");
    let before = PhpType::parse(
        "array{count: 0, head: null}|array{count: 1, head: array{value: int, next: null}}",
    );
    let now = PhpType::parse(
        "array{count: 0, head: null}|array{count: 1|2, head: array{value: int, next: array{value: int, next: null}|null}}",
    );
    let folded = now
        .fold_loop_nesting(&before, &entered)
        .expect("the entry nests the one before it");
    assert_eq!(
        folded.to_string(),
        "array{count: 0, head: null}|array{count: 1|2, head: __recursive<array{value: int, next: __recursion|null}>}"
    );
}

#[test]
fn value_nested_two_levels_a_pass_folds_into_the_one_level_recursion() {
    // `$a = [$a]` in two loops, which wraps it twice in one pass of the
    // outer loop.
    let before = PhpType::parse("0|array{0|array{0}}");
    let now = PhpType::parse("0|array{0|array{0|array{0|array{0}}}}");
    let folded = now
        .fold_loop_nesting(&before, &PhpType::parse("0"))
        .expect("the value nests the one before it");
    assert_eq!(folded.to_string(), "0|__recursive<array{0|__recursion}>");
}

#[test]
fn shape_parts_lists_the_entries_of_a_sealed_or_unsealed_shape() {
    let sealed = PhpType::parse("array{name: string, age?: int}");
    let parts = sealed.shape_parts().unwrap();
    assert_eq!(parts.entries.len(), 2);
    assert!(parts.tail.is_none());
    assert!(!parts.is_list);

    let unsealed = PhpType::parse("array{name: string, ...<int, User>}");
    let parts = unsealed.shape_parts().unwrap();
    assert_eq!(parts.entries.len(), 1);
    assert_eq!(parts.entries[0].key.as_deref(), Some("name"));
    let (tail_key, tail_value) = parts.tail.unwrap();
    assert_eq!(tail_key.to_string(), "int");
    assert_eq!(tail_value.to_string(), "User");
    assert!(!parts.is_list);

    let sealed_list = PhpType::parse("list{string, int}");
    let parts = sealed_list.shape_parts().unwrap();
    assert!(parts.tail.is_none());
    assert!(parts.is_list);

    let unsealed_list = PhpType::parse("list{string, ...<int>}");
    let parts = unsealed_list.shape_parts().unwrap();
    assert_eq!(parts.entries.len(), 1);
    assert_eq!(parts.tail.unwrap().0.to_string(), "int");
    assert!(parts.is_list);
}

#[test]
fn shape_parts_is_none_for_anything_that_is_not_itself_a_shape() {
    for spelling in [
        "array<string, int>",
        "list<int>",
        "array",
        "object{name: string}",
        "?array{name: string}",
        "array{name: string}|null",
        "array{...<string, int>}",
    ] {
        assert!(
            PhpType::parse(spelling).shape_parts().is_none(),
            "{spelling}"
        );
    }
}

#[test]
fn shape_key_type_is_the_literal_the_key_spells() {
    assert_eq!(shape_key_type("name").to_string(), "'name'");
    assert_eq!(shape_key_type("7").to_string(), "7");
    // A string that merely looks numeric is not an integer key.
    assert_eq!(shape_key_type("07").to_string(), "'07'");
    // A class-constant key is stored as its spelling, which is not the key.
    assert_eq!(
        shape_key_type("Foo::class").to_string(),
        "class-string<Foo>"
    );
    assert_eq!(shape_key_type("Foo::BAR").to_string(), "array-key");
}

#[test]
fn shape_entries_non_shape_returns_none() {
    assert!(PhpType::parse("string").shape_entries().is_none());
    assert!(PhpType::parse("array<int>").shape_entries().is_none());
}

#[test]
fn is_array_shape_test() {
    assert!(PhpType::parse("array{name: string}").is_array_shape());
    assert!(PhpType::parse("?array{name: string}").is_array_shape());
    assert!(PhpType::parse("array{name: string}|null").is_array_shape());
    assert!(!PhpType::parse("array<int>").is_array_shape());
    assert!(!PhpType::parse("object{name: string}").is_array_shape());
}

#[test]
fn is_object_shape_test() {
    assert!(PhpType::parse("object{name: string}").is_object_shape());
    assert!(PhpType::parse("?object{name: string}").is_object_shape());
    assert!(!PhpType::parse("array{name: string}").is_object_shape());
    assert!(!PhpType::parse("string").is_object_shape());
}

#[test]
fn join_shapes_one_sided_key_becomes_optional() {
    let a = PhpType::parse("array{a: int}");
    let b = PhpType::parse("array{a: int, b: string}");
    assert_eq!(
        a.join_shapes(&b),
        Some(PhpType::parse("array{a: int, b?: string}"))
    );
    // Symmetric: the missing side still makes the key optional.
    assert_eq!(
        b.join_shapes(&a),
        Some(PhpType::parse("array{a: int, b?: string}"))
    );
}

#[test]
fn join_shapes_shared_key_unions_value_types() {
    let a = PhpType::parse("array{a: int}");
    let b = PhpType::parse("array{a: string}");
    assert_eq!(
        a.join_shapes(&b),
        Some(PhpType::parse("array{a: int|string}"))
    );
}

#[test]
fn join_shapes_identical_values_stay_single() {
    let a = PhpType::parse("array{a: int, b: string}");
    let b = PhpType::parse("array{a: int, b: string}");
    assert_eq!(a.join_shapes(&b), Some(a.clone()));
}

#[test]
fn join_shapes_optional_on_either_side_stays_optional() {
    let a = PhpType::parse("array{a?: int}");
    let b = PhpType::parse("array{a: int}");
    assert_eq!(a.join_shapes(&b), Some(PhpType::parse("array{a?: int}")));
}

#[test]
fn join_shapes_nested_shapes_join_recursively() {
    let a = PhpType::parse("array{data: array{x: int}}");
    let b = PhpType::parse("array{data: array{x: int, y: string}}");
    assert_eq!(
        a.join_shapes(&b),
        Some(PhpType::parse("array{data: array{x: int, y?: string}}"))
    );
}

#[test]
fn join_shapes_value_union_dedups_equivalent_members() {
    // int|string joined with string|float keeps each member once.
    let a = PhpType::parse("array{a: int|string}");
    let b = PhpType::parse("array{a: string|float}");
    assert_eq!(
        a.join_shapes(&b),
        Some(PhpType::parse("array{a: int|string|float}"))
    );
}

#[test]
fn join_shapes_nullable_side_makes_join_nullable() {
    let a = PhpType::parse("?array{a: int}");
    let b = PhpType::parse("array{a: int, b: string}");
    assert_eq!(
        a.join_shapes(&b),
        Some(PhpType::parse("?array{a: int, b?: string}"))
    );
}

#[test]
fn join_shapes_union_with_null_does_not_accumulate_variants() {
    let mut joined = PhpType::parse("array{a: int}|null");
    let b = PhpType::parse("array{a: int, b: string}|null");
    for _ in 0..100 {
        joined = joined.join_shapes(&b).unwrap();
    }
    assert_eq!(joined, PhpType::parse("?array{a: int, b?: string}"));
}

#[test]
fn join_shapes_pairs_an_appended_slot_by_index() {
    // The entry an append adds beside named keys occupies the index it
    // sits at, so the branch that did not append leaves it optional
    // rather than producing a second variant of the whole shape. The
    // index comes along, since a positional spelling would count the
    // entries after an absent one out at the wrong index.
    let appended = PhpType::parse("array{name: string, Pen}");
    assert_eq!(
        appended.join_shapes(&PhpType::parse("array{name: string}")),
        Some(PhpType::parse("array{name: string, 0?: Pen}"))
    );
    // Two bare lists of values describe unrelated arrays, so pairing
    // their slots up would invent a row neither one holds.
    let positional = PhpType::parse("array{int, string}");
    let keyed = PhpType::parse("array{a: int}");
    assert_eq!(
        positional.join_shapes(&PhpType::parse("array{float}")),
        None
    );
    assert_eq!(positional.join_shapes(&keyed), None);
    assert_eq!(keyed.join_shapes(&positional), None);
    // Non-shape types never join.
    assert_eq!(
        keyed.join_shapes(&PhpType::parse("array<int, string>")),
        None
    );
    assert_eq!(PhpType::string().join_shapes(&keyed), None);
}

#[test]
fn join_shapes_positional_entry_anchors_to_an_agreeing_explicit_key() {
    // A positional shape's slot 0 is exactly the same runtime slot an
    // explicit `0:` key names, so when the two sides agree on the value
    // there, the explicit key is just a longer spelling of the same
    // position and pairing them is safe.
    let positional = PhpType::parse("array{'a'}");
    let keyed = PhpType::parse("array{0: 'a', 1: 'b'}");
    assert_eq!(
        positional.join_shapes(&keyed),
        Some(PhpType::parse("array{'a', 1?: 'b'}"))
    );
    assert_eq!(
        keyed.join_shapes(&positional),
        Some(PhpType::parse("array{0: 'a', 1?: 'b'}"))
    );

    // `mixed` on either side is a wildcard: it never contradicts whatever
    // the other side holds there.
    assert_eq!(
        PhpType::parse("array{mixed}").join_shapes(&PhpType::parse("array{0: mixed, 1?: int}")),
        Some(PhpType::parse("array{mixed, 1?: int}"))
    );

    // A value the two sides disagree on means these are two
    // differently-tagged alternatives that merely share a length, not one
    // shape spelled two ways, so the whole pairing is refused.
    assert_eq!(
        positional.join_shapes(&PhpType::parse("array{0: 1, 1: 'b'}")),
        None
    );

    // An empty shape shares no key with anything, so it must not be free
    // to absorb an unrelated positional shape just because nothing
    // contradicts it.
    assert_eq!(positional.join_shapes(&PhpType::parse("array{}")), None);
}

#[test]
fn join_shapes_key_order_is_first_side_then_new_keys() {
    let a = PhpType::parse("array{b: int, a: int}");
    let b = PhpType::parse("array{c: int, a: int}");
    assert_eq!(
        a.join_shapes(&b),
        Some(PhpType::parse("array{b?: int, a: int, c?: int}"))
    );
}

#[test]
fn join_shapes_key_missing_from_one_side_keeps_its_place() {
    let narrowed = PhpType::parse("array{a?: int, c?: int}");
    let declared = PhpType::parse("array{a?: int, b: int, c?: int}");
    assert_eq!(
        narrowed.join_shapes(&declared),
        Some(PhpType::parse("array{a?: int, b?: int, c?: int}"))
    );
    let narrowed = PhpType::parse("array{b: int}");
    let declared = PhpType::parse("array{a: int, b: int}");
    assert_eq!(
        narrowed.join_shapes(&declared),
        Some(PhpType::parse("array{a?: int, b: int}"))
    );
}

#[test]
fn union_folds_a_shape_wholly_covered_by_another_member() {
    // `array{mixed}` names the same one-entry array `array{0: mixed, 1?:
    // string|null}` already allows when key `1` is absent, so the union
    // is just the wider shape.
    assert_eq!(
        PhpType::parse("array{mixed}|array{0: mixed, 1?: string|null}"),
        PhpType::parse("array{0: mixed, 1?: string|null}")
    );
    // Order does not matter.
    assert_eq!(
        PhpType::parse("array{0: mixed, 1?: string|null}|array{mixed}"),
        PhpType::parse("array{0: mixed, 1?: string|null}")
    );
}

#[test]
fn union_keeps_shapes_that_only_subtype_rather_than_match_exactly() {
    // A literal value is a subtype of its base type, but the two shapes
    // are not the same array: folding on subtype containment alone would
    // drop the more precise literal-tuple alternative.
    let union = PhpType::union(vec![
        PhpType::parse("list{'a', bool}"),
        PhpType::parse("array{string, bool}"),
    ]);
    assert_eq!(union.union_members().len(), 2);
}

#[test]
fn a_docblock_union_joins_its_shapes_the_way_phpstan_does() {
    let joined = |written: &str| PhpType::parse(written).to_string();

    // Shapes holding the same keys fold when one entry's values tell them
    // apart, and stay apart when more than one does.
    assert_eq!(
        joined("array{a: int, b: string}|array{a: string, b: string}"),
        "array{a: int|string, b: string}"
    );
    assert_eq!(
        joined("array{a: int, b: int}|array{a: string, b: string}"),
        "array{a: int, b: int}|array{a: string, b: string}"
    );
    // A shape holding one key stays apart from another holding values that
    // rule its own out, and folds into one whose values take its in.
    assert_eq!(
        joined("array{a: int}|array{a: string}"),
        "array{a: int}|array{a: string}"
    );
    assert_eq!(
        joined("array{a: int}|array{a: int|string}"),
        "array{a: int|string}"
    );
    assert_eq!(joined("array{1}|array{float}"), "array{1}|array{float}");
    // A shape holding one more key takes in the one it adds that key to,
    // but not one whose values differ.
    assert_eq!(
        joined("array{'ab'}|array{'ab', 'xy'}"),
        "array{'ab', 1?: 'xy'}"
    );
    assert_eq!(
        joined("array{'xy'}|array{'ab', 'xy'}"),
        "array{'xy'}|array{'ab', 'xy'}"
    );
    // A tagged union stays one.
    assert_eq!(
        joined("array{type: 'a', x: int}|array{type: 'b', y: string}"),
        "array{type: 'a', x: int}|array{type: 'b', y: string}"
    );
    // Arrays that share only `[]` count as holding different values.
    assert_eq!(
        joined("array{t: 1, jobs: array<string, string>}|array{t: 2, jobs: array<string, int>}"),
        "array{t: 1, jobs: array<string, string>}|array{t: 2, jobs: array<string, int>}"
    );
    // The empty array stays apart from a shape that requires an entry.
    assert_eq!(joined("array{}|array{a: int}"), "array{}|array{a: int}");
}

/// The alternatives of the union `written` spells, joined as the values two
/// branches leave are.
fn branch_join_of(written: &str) -> PhpType {
    let mut shapes: Vec<PhpType> = PhpType::parse(written)
        .union_members()
        .into_iter()
        .cloned()
        .collect();
    let groups: Vec<usize> = (0..shapes.len()).collect();
    PhpType::join_shape_alternatives(&mut shapes, &groups);
    PhpType::union_of_joined_shapes(shapes)
}

#[test]
fn a_join_of_shapes_joins_the_shapes_a_shared_entry_holds() {
    let joined = |written: &str| PhpType::parse(written).to_string();
    let branch_joined = |written: &str| branch_join_of(written).to_string();

    assert_eq!(
        joined("array{a: int, b: array{x: 1, y: 2}}|array{a: int, b: array{x: 1, y: 3}}"),
        "array{a: int, b: array{x: 1, y: 2|3}}"
    );
    // At every level.
    assert_eq!(
        joined("array{b: array{c: array{x: 1}}}|array{b: array{c: array{x: 1, y: 3}}}"),
        "array{b: array{c: array{x: 1, y?: 3}}}"
    );
    // Shapes differing in two entries stay apart in a union a docblock
    // spells out, and fold in a branch join.
    let written = "array{a: array{x: 1}, b: array{c: array{x: 1}}}|array{a: array{x: 1, w: 2}, b: array{c: array{x: 1, y: 3}}}";
    assert_eq!(joined(written), written);
    assert_eq!(
        branch_joined(written),
        "array{a: array{x: 1, w?: 2}, b: array{c: array{x: 1, y?: 3}}}"
    );
    // Each shape one entry holds joins the shape of the other it folds
    // with, beside whatever else the two hold.
    assert_eq!(
        joined(
            "array{a: int, b: array{x: 1}|array{z: 9}}|array{a: int, b: array{x: 1, y: 3}|array{z: 9, w: 8}}"
        ),
        "array{a: int, b: array{x: 1, y?: 3}|array{z: 9, w?: 8}}"
    );
    assert_eq!(
        joined("array{b: array{x: 1}|int}|array{b: array{x: 1, y: 3}|string}"),
        "array{b: int|array{x: 1, y?: 3}|string}"
    );
    assert_eq!(
        joined("array{b: array{x: 1, y: 3}}|array{b: array{x: 1}|null}"),
        "array{b: array{x: 1, y?: 3}|null}"
    );
    assert_eq!(
        joined("array{b: list{1}}|array{b: list{1, 2}}"),
        "array{b: list{1, 1?: 2}}"
    );
    // Shapes that do not fold stay side by side, as they did.
    assert_eq!(
        joined("array{b: array{t: 'a', x: 1}, c: int}|array{b: array{t: 'b', y: 3}, c: int}"),
        "array{b: array{t: 'a', x: 1}|array{t: 'b', y: 3}, c: int}"
    );
    assert_eq!(
        joined("array{a: int, b: array{x: 1, y: 2}}|array{a: int, b: array{x: 1, z: 3}}"),
        "array{a: int, b: array{x: 1, y: 2}|array{x: 1, z: 3}}"
    );
}

#[test]
fn a_nested_shape_holding_more_keys_does_not_keep_two_shapes_apart() {
    let joined = |written: &str| PhpType::parse(written).to_string();

    // A shape holding more keys than the one it is compared with is still a
    // value that one takes in, whichever of the two comes first.
    assert_eq!(
        joined("array{b: array{x: 1}}|array{b: array{x: 1, y: 3}}"),
        "array{b: array{x: 1, y?: 3}}"
    );
    assert_eq!(
        joined("array{b: array{x: 1, y: 3}}|array{b: array{x: 1}}"),
        "array{b: array{x: 1, y?: 3}}"
    );
    // Two such entries keep the shapes apart in a union a docblock spells
    // out, since folding them would pair `a` with a `y` lacking `b`, and
    // fold in a branch join.
    for written in [
        "array{x: array{k: 0}, y: array{k: 0}}|array{x: array{k: 0, a: 1}, y: array{k: 0, b: 's'}}",
        "array{x: array{k: 0, a: 1}, y: array{k: 0, b: 's'}}|array{x: array{k: 0}, y: array{k: 0}}",
    ] {
        assert_eq!(joined(written), written);
        assert_eq!(
            branch_join_of(written).to_string(),
            "array{x: array{k: 0, a?: 1}, y: array{k: 0, b?: 's'}}"
        );
    }
    // So in a branch join the one entry two shapes may differ in is still
    // theirs to spend, while a union a docblock spells out keeps the tag
    // apart from the nested shape it goes with.
    for written in [
        "array{t: 'a', b: array{x: 1}}|array{t: 'b', b: array{x: 1, y: 3}}",
        "array{t: 'a', b: array{x: 1, y: 3}}|array{t: 'b', b: array{x: 1}}",
    ] {
        assert_eq!(joined(written), written);
        assert_eq!(
            branch_join_of(written).to_string(),
            "array{t: 'a'|'b', b: array{x: 1, y?: 3}}"
        );
    }
    // The shapes around them fold even where the nested ones do not.
    assert_eq!(
        joined("array{b: array{x: 1, y: 2, z: 3}}|array{b: array{x: 1}}"),
        "array{b: array{x: 1, y: 2, z: 3}|array{x: 1}}"
    );
    assert_eq!(
        joined("array{b: array{x: 1, y?: 2}}|array{b: array{x: 1, z: 3}}"),
        "array{b: array{x: 1, y?: 2}|array{x: 1, z: 3}}"
    );
    assert_eq!(
        joined("array{b: array{x: 1, z: 3}}|array{b: array{x: 1, y?: 2}}"),
        "array{b: array{x: 1, z: 3}|array{x: 1, y?: 2}}"
    );
}

#[test]
fn nested_shapes_that_rule_each_other_out_keep_two_shapes_apart() {
    let apart = |written: &str| assert_eq!(PhpType::parse(written).to_string(), written);

    // Each requires a key the other does not list.
    apart("array{b: array{x: 1, y: 2}}|array{b: array{x: 1, z: 3}}");
    // An entry both list holds a different value in each.
    apart("array{b: array{x: 1}}|array{b: array{x: 2, y: 3}}");
    apart("array{b: array{t: 'a', x: 1}}|array{b: array{t: 'b', y: 3}}");
    apart("array{b: array{c: array{x: 1}}}|array{b: array{c: array{x: 2, y: 3}}}");
    // The empty array and an array that requires an entry.
    apart("array{b: array{}}|array{b: array{x: 1}}");
    apart("array{b: array{x: 1}}|array{b: array{}}");
}

#[test]
fn arrays_whose_keys_rule_each_other_out_keep_two_shapes_apart() {
    let joined = |written: &str| PhpType::parse(written).to_string();
    let apart = |written: &str| assert_eq!(joined(written), written);

    apart("array{a: array<int, string>}|array{a: array<string, string>}");
    apart("array{a: array<string, int>}|array{a: array{1}}");
    apart("array{a: list<string>}|array{a: array{x: 'p'}}");
    apart("array{a: array<'x'|'y', int>}|array{a: array{z: 1}}");
    apart("array{t: 1, a: array<int, string>}|array{t: 2, a: array<string, string>}");
    // Below a nested shape as well.
    apart("array{b: array{x: list<string>, y: 'p'}}|array{b: array{x: array{k: 'p'}}}");
    // Keys the two may share do not, nor does an array that names no key
    // type, and one entry of several may still differ.
    assert_eq!(
        joined("array{a: array<'x'|'y', int>}|array{a: array{x: 1}}"),
        "array{a: array<'x'|'y', int>}"
    );
    assert_eq!(
        joined("array{a: array<string>}|array{a: array{x: 'p'}}"),
        "array{a: array<string>}"
    );
    assert_eq!(
        joined("array{a: array<array-key, int>}|array{a: array{x: 1}}"),
        "array{a: array<array-key, int>}"
    );
    assert_eq!(
        joined("array{a: array<int, string>, b: 1}|array{a: array<string, string>, b: 1}"),
        "array{a: array<int|string, string>, b: 1}"
    );
}

#[test]
fn a_large_union_folds_only_shapes_holding_the_same_keys() {
    // Past the keys PHPStan can number, shapes holding the same keys fold
    // whatever their entries hold, and others are left apart.
    let shape = |first: &str, extra: Option<&str>| {
        let mut entries: Vec<String> = vec![format!("0: {first}"), format!("1: {first}")];
        entries.extend((2..64).map(|key| format!("{key}: bool")));
        entries.extend(extra.map(str::to_string));
        PhpType::parse(&format!("array{{{}}}", entries.join(", ")))
    };
    let joined = PhpType::union_joining_shapes(vec![shape("int", None), shape("null", None)]);
    assert_eq!(joined, shape("int|null", None));
    let apart =
        PhpType::union_joining_shapes(vec![shape("int", None), shape("null", Some("x: 1"))]);
    assert_eq!(apart.union_members().len(), 2);
}

#[test]
fn object_shape_property_type_test() {
    let ty = PhpType::parse("object{name: string, user: User}");
    assert_eq!(
        ty.object_shape_property_type("user"),
        Some(&PhpType::named(atom("User")))
    );
    assert_eq!(
        ty.object_shape_property_type("name"),
        Some(&PhpType::string())
    );
    assert_eq!(ty.object_shape_property_type("missing"), None);
}

#[test]
fn object_shape_structure() {
    let ty = PhpType::parse("object{name: string}");
    match ty.kind() {
        TypeKind::ObjectShape(entries) => {
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].key, Some("name".to_owned()));
            assert_eq!(entries[0].value_type, PhpType::string());
        }
        other => panic!("Expected ObjectShape, got {other:?}"),
    }
}

#[test]
fn slice_structure() {
    let ty = PhpType::parse("Foo[]");
    match ty.kind() {
        TypeKind::Array(inner) => {
            assert_eq!(*inner, PhpType::named(atom("Foo")));
        }
        other => panic!("Expected Array (slice), got {other:?}"),
    }
}

#[test]
fn conditional_structure() {
    let ty = PhpType::parse("$this is string ? int : float");
    match ty.kind() {
        TypeKind::Conditional(c) => {
            assert_eq!(c.param, "$this");
            assert!(!c.negated);
            assert_eq!(c.condition, PhpType::string());
            assert_eq!(c.then_type, PhpType::int());
            assert_eq!(c.else_type, PhpType::float());
        }
        other => panic!("Expected Conditional, got {other:?}"),
    }
}

#[test]
fn int_range_structure() {
    let ty = PhpType::parse("int<0, 100>");
    match ty.kind() {
        TypeKind::IntRange(min, max) => {
            assert_eq!(min, "0");
            assert_eq!(max, "100");
        }
        other => panic!("Expected IntRange, got {other:?}"),
    }
}

#[test]
fn key_of_structure() {
    let ty = PhpType::parse("key-of<T>");
    match ty.kind() {
        TypeKind::KeyOf(inner) => {
            assert_eq!(*inner, PhpType::named(atom("T")));
        }
        other => panic!("Expected KeyOf, got {other:?}"),
    }
}

#[test]
fn value_of_structure() {
    let ty = PhpType::parse("value-of<T>");
    match ty.kind() {
        TypeKind::ValueOf(inner) => {
            assert_eq!(*inner, PhpType::named(atom("T")));
        }
        other => panic!("Expected ValueOf, got {other:?}"),
    }
}

#[test]
fn value_of_shape_dedups_non_adjacent_values() {
    // `value-of<array{a: int, b: string, c: int}>` must collapse the
    // two non-adjacent `int` values into a single union member.
    let ty = PhpType::parse("value-of<array{a: int, b: string, c: int}>");
    // `substitute` short-circuits on an empty map, so pass an unrelated
    // binding to force the `value-of` evaluation path to run.
    let subs = std::collections::HashMap::from([("T".to_string(), PhpType::named(atom("int")))]);
    let evaluated = ty.substitute(&subs);
    match &evaluated.kind() {
        TypeKind::Union(members) => {
            assert_eq!(
                members.len(),
                2,
                "expected int|string (deduped), got {evaluated:?}"
            );
        }
        other => panic!("Expected a 2-member union, got {other:?}"),
    }
}

#[test]
fn literal_int() {
    let ty = PhpType::parse("42");
    assert_eq!(ty, PhpType::literal_int("42"));
}

#[test]
fn literal_string() {
    let ty = PhpType::parse("'foo'");
    assert_eq!(ty, PhpType::literal_string_raw("'foo'"));
}

#[test]
fn widen_scalar_literals_handles_direct_wrapped_and_nested_union_types() {
    assert_eq!(
        PhpType::literal_string_raw("'draft'").widen_scalar_literals(),
        PhpType::string()
    );
    assert_eq!(
        PhpType::literal_int("42").widen_scalar_literals(),
        PhpType::int()
    );
    assert_eq!(
        PhpType::literal_float("1.5").widen_scalar_literals(),
        PhpType::float()
    );

    let nested = PhpType::union(vec![
        PhpType::union(vec![
            PhpType::literal_int("1"),
            PhpType::literal_float("1.5"),
        ]),
        PhpType::literal_int("2"),
    ]);
    assert_eq!(
        nested.widen_scalar_literals(),
        PhpType::union(vec![PhpType::int(), PhpType::float()])
    );

    let nullable = PhpType::nullable(PhpType::literal_string_raw("'draft'"));
    assert_eq!(
        nullable.widen_scalar_literals(),
        PhpType::nullable(PhpType::string())
    );
}

#[test]
fn widen_scalar_literals_does_not_rewrite_structural_payloads() {
    let generic = PhpType::generic("Box", vec![PhpType::literal_string_raw("'draft'")]);
    let shape = PhpType::array_shape(vec![ShapeEntry {
        key: Some("state".to_string()),
        value_type: PhpType::literal_string_raw("'draft'"),
        optional: false,
    }]);
    let callable = PhpType::parse("callable(): 'draft'");

    assert_eq!(generic.widen_scalar_literals(), generic);
    assert_eq!(shape.widen_scalar_literals(), shape);
    assert_eq!(callable.widen_scalar_literals(), callable);

    let union = PhpType::union(vec![
        generic.clone(),
        PhpType::literal_string_raw("'outside'"),
    ]);
    assert_eq!(
        union.widen_scalar_literals(),
        PhpType::union(vec![generic, PhpType::string()])
    );
}

#[test]
fn int_coercible_array_keys_include_numeric_literals_but_not_null() {
    assert!(PhpType::literal_int("1").is_int_coercible_key());
    assert!(PhpType::literal_float("1.5").is_int_coercible_key());
    assert!(PhpType::parse("int<1, 10>").is_int_coercible_key());
    assert!(
        PhpType::union(vec![
            PhpType::literal_int("1"),
            PhpType::literal_float("1.5"),
        ])
        .is_int_coercible_key()
    );
    assert!(!PhpType::null().is_int_coercible_key());
    assert!(!PhpType::nullable(PhpType::int()).is_int_coercible_key());
    assert!(PhpType::named(atom("number")).is_int_coercible_key());
    assert!(!PhpType::named(atom("Number")).is_int_coercible_key());
}

#[test]
fn parse_model_property_generic() {
    let ty = PhpType::parse("model-property<Process>");
    assert_eq!(
        ty,
        PhpType::generic("model-property", vec![PhpType::named(atom("Process"))])
    );
}

#[test]
fn parse_model_property_nested_in_array() {
    let ty = PhpType::parse("array<model-property<Process>, mixed>");
    assert_eq!(
        ty,
        PhpType::generic(
            "array",
            vec![
                PhpType::generic("model-property", vec![PhpType::named(atom("Process"))]),
                PhpType::mixed(),
            ]
        )
    );
}

/// `view-string` is a string, not a class and not an unknown pseudo-type
/// degraded to `mixed`, so a parameter declaring it still reads as the
/// string it is everywhere a string is expected.
#[test]
fn view_string_is_a_string_subtype() {
    let view_string = PhpType::parse("view-string");
    assert_eq!(view_string, PhpType::named(atom("view-string")));
    assert!(view_string.is_string_subtype());
    assert!(view_string.is_subtype_of(&PhpType::string()));
    assert!(PhpType::literal_string_raw("'users.profile'").is_subtype_of(&view_string));
    // A plain `string` is not known to name a template.
    assert!(!PhpType::string().is_subtype_of(&view_string));
}

/// Which spellings demand a template name. A union that also admits a
/// plain `string` says nothing a bare `string` does not, so demanding a
/// template of it would report code the declaration permits.
#[test]
fn view_string_demanding_types() {
    for demanding in [
        "view-string",
        "?view-string",
        "view-string|null",
        "view-string|\\Illuminate\\View\\View",
    ] {
        assert!(
            PhpType::parse(demanding).is_view_string(),
            "{demanding} should demand a template name"
        );
    }
    for permissive in [
        "string",
        "view-string|string",
        "non-empty-string",
        "array<view-string>",
        "int",
    ] {
        assert!(
            !PhpType::parse(permissive).is_view_string(),
            "{permissive} should not demand a template name"
        );
    }
}

#[test]
fn parse_laravel_model_type_operators() {
    for name in ["builder-of", "collection-of", "factory-of", "relation-of"] {
        let ty = PhpType::parse(&format!("array<{name}<User|Post>>"));
        assert_eq!(
            ty,
            PhpType::generic(
                "array",
                vec![PhpType::generic(
                    name,
                    vec![PhpType::union(vec![
                        PhpType::named(atom("User")),
                        PhpType::named(atom("Post")),
                    ])],
                )],
            ),
        );
    }
    assert_eq!(
        PhpType::parse("builder-of<User, 'posts.comments'>"),
        PhpType::generic(
            "builder-of",
            vec![
                PhpType::named(atom("User")),
                PhpType::literal_string_raw("'posts.comments'")
            ]
        ),
    );
    assert_eq!(
        PhpType::parse("relation-of<User, 'posts.comments'>"),
        PhpType::generic(
            "relation-of",
            vec![
                PhpType::named(atom("User")),
                PhpType::literal_string_raw("'posts.comments'"),
            ]
        )
    );
}

// ─── extract_value_type tests ───────────────────────────────────────────

#[test]
fn extract_value_type_array_slice() {
    let ty = PhpType::parse("User[]");
    let val = ty.extract_value_type(true).unwrap();
    assert_eq!(*val, PhpType::named(atom("User")));
}

#[test]
fn extract_value_type_array_slice_scalar_skipped() {
    let ty = PhpType::parse("int[]");
    assert!(ty.extract_value_type(true).is_none());
}

#[test]
fn extract_value_type_array_slice_scalar_not_skipped() {
    let ty = PhpType::parse("int[]");
    let val = ty.extract_value_type(false).unwrap();
    assert_eq!(*val, PhpType::int());
}

#[test]
fn extract_value_type_list() {
    let ty = PhpType::parse("list<User>");
    let val = ty.extract_value_type(true).unwrap();
    assert_eq!(*val, PhpType::named(atom("User")));
}

#[test]
fn iterable_element_type_positional_shape_unions_values() {
    // Iterating a heterogeneous tuple yields the union of its
    // positional value types.
    let ty = PhpType::parse("array{int, string}");
    let elem = ty.iterable_element_type().unwrap();
    assert_eq!(
        elem,
        PhpType::union(vec![PhpType::int(), PhpType::string()])
    );
}

#[test]
fn iterable_element_type_homogeneous_shape_collapses() {
    // A shape whose entries share a type iterates to that single type,
    // not a redundant union.
    let ty = PhpType::parse("array{User, User}");
    let elem = ty.iterable_element_type().unwrap();
    assert_eq!(elem, PhpType::named(atom("User")));
}

#[test]
fn iterable_element_type_delegates_for_generics() {
    // Non-shape iterables behave exactly like extract_value_type(false).
    let ty = PhpType::parse("list<User>");
    assert_eq!(
        ty.iterable_element_type().unwrap(),
        PhpType::named(atom("User"))
    );
}

#[test]
fn iterable_element_type_joins_every_union_member() {
    let ty = PhpType::union(vec![
        PhpType::parse("list<int>"),
        PhpType::parse("array<string, float>"),
    ]);
    assert_eq!(
        ty.iterable_element_type().unwrap(),
        PhpType::union(vec![PhpType::int(), PhpType::float()])
    );
}

#[test]
fn extract_value_type_array_two_params() {
    let ty = PhpType::parse("array<int, User>");
    let val = ty.extract_value_type(true).unwrap();
    assert_eq!(*val, PhpType::named(atom("User")));
}

#[test]
fn extract_value_type_collection() {
    let ty = PhpType::parse("Collection<int, User>");
    let val = ty.extract_value_type(true).unwrap();
    assert_eq!(*val, PhpType::named(atom("User")));
}

#[test]
fn extract_value_type_generator() {
    // Generator<TKey, TValue, TSend, TReturn> — value is 2nd param
    let ty = PhpType::parse("Generator<int, User, mixed, void>");
    let val = ty.extract_value_type(true).unwrap();
    assert_eq!(*val, PhpType::named(atom("User")));
}

#[test]
fn extract_value_type_generator_single_param() {
    // Single-param Generator<User> — treated as value type
    let ty = PhpType::parse("Generator<User>");
    let val = ty.extract_value_type(true).unwrap();
    assert_eq!(*val, PhpType::named(atom("User")));
}

#[test]
fn extract_value_type_nullable() {
    let ty = PhpType::parse("?list<User>");
    let val = ty.extract_value_type(true).unwrap();
    assert_eq!(*val, PhpType::named(atom("User")));
}

#[test]
fn extract_value_type_scalar_returns_none() {
    let ty = PhpType::int();
    assert!(ty.extract_value_type(true).is_none());
}

#[test]
fn extract_value_type_plain_class_returns_none() {
    let ty = PhpType::named(atom("User"));
    assert!(ty.extract_value_type(true).is_none());
}

#[test]
fn extract_value_type_union_with_generic_array() {
    // User|array<User> — the array member carries the element type.
    let ty = PhpType::parse("User|array<User>");
    let val = ty.extract_value_type(true).unwrap();
    assert_eq!(val, &PhpType::named(atom("User")));
}

#[test]
fn extract_value_type_union_with_array_slice() {
    // string|User[] — the array-slice member carries the element type.
    let ty = PhpType::parse("string|User[]");
    let val = ty.extract_value_type(true).unwrap();
    assert_eq!(val, &PhpType::named(atom("User")));
}

#[test]
fn extract_value_type_union_no_array_member() {
    // string|int — no array-like member, so no value type.
    let ty = PhpType::parse("string|int");
    assert!(ty.extract_value_type(false).is_none());
}

#[test]
fn extract_value_type_union_skips_scalar_element() {
    // User|array<int> — with skip_scalar=true, the int element is skipped.
    let ty = PhpType::parse("User|array<int>");
    assert!(ty.extract_value_type(true).is_none());
}

#[test]
fn extract_value_type_union_includes_scalar_element() {
    // User|array<int> — with skip_scalar=false, the int element is returned.
    let ty = PhpType::parse("User|array<int>");
    let val = ty.extract_value_type(false).unwrap();
    assert_eq!(val, &PhpType::named(atom("int")));
}

#[test]
fn extract_value_type_shape_element_with_class_value_not_skipped() {
    // array<int, array{price: Decimal}> — the shape element carries a
    // non-scalar value, so skip_scalar=true must not discard it.
    let ty = PhpType::parse("array<int, array{price: Decimal}>");
    let val = ty.extract_value_type(true).unwrap();
    assert!(matches!(val.kind(), TypeKind::ArrayShape(..)));
}

#[test]
fn extract_value_type_shape_element_all_scalar_skipped() {
    // array<int, array{count: int}> — every shape value is scalar, so
    // skip_scalar=true skips the element.
    let ty = PhpType::parse("array<int, array{count: int}>");
    assert!(ty.extract_value_type(true).is_none());
}

// ─── extract_key_type tests ─────────────────────────────────────────────

#[test]
fn extract_key_type_two_params() {
    let ty = PhpType::parse("array<string, User>");
    let key = ty.extract_key_type(false).unwrap();
    assert_eq!(*key, PhpType::string());
}

#[test]
fn extract_key_type_scalar_skipped() {
    let ty = PhpType::parse("array<int, User>");
    assert!(ty.extract_key_type(true).is_none());
}

#[test]
fn extract_key_type_single_param_returns_none() {
    let ty = PhpType::parse("list<User>");
    assert!(ty.extract_key_type(false).is_none());
}

#[test]
fn extract_key_type_slice_returns_none() {
    let ty = PhpType::parse("User[]");
    assert!(ty.extract_key_type(false).is_none());
}

#[test]
fn extract_key_type_class_key() {
    let ty = PhpType::parse("array<Request, Response>");
    let key = ty.extract_key_type(true).unwrap();
    assert_eq!(*key, PhpType::named(atom("Request")));
}

#[test]
fn extract_key_type_union_with_keyed_array() {
    // User|array<string, User> — the array member carries the key type.
    let ty = PhpType::parse("User|array<string, User>");
    let key = ty.extract_key_type(false).unwrap();
    assert_eq!(*key, PhpType::named(atom("string")));
}

#[test]
fn extract_key_type_union_no_keyed_member() {
    // string|int — no array-like member, so no key type.
    let ty = PhpType::parse("string|int");
    assert!(ty.extract_key_type(false).is_none());
}

// ─── non_null_type tests ────────────────────────────────────────────────

#[test]
fn non_null_type_nullable() {
    let ty = PhpType::parse("?User");
    let non_null = ty.non_null_type().unwrap();
    assert_eq!(non_null, PhpType::named(atom("User")));
}

#[test]
fn non_null_type_union_with_null() {
    let ty = PhpType::parse("User|null");
    let non_null = ty.non_null_type().unwrap();
    assert_eq!(non_null, PhpType::named(atom("User")));
}

#[test]
fn non_null_type_union_multiple_non_null() {
    let ty = PhpType::parse("User|Admin|null");
    let non_null = ty.non_null_type().unwrap();
    match non_null.kind() {
        TypeKind::Union(members) => {
            assert_eq!(members.len(), 2);
            assert_eq!(members[0], PhpType::named(atom("User")));
            assert_eq!(members[1], PhpType::named(atom("Admin")));
        }
        other => panic!("Expected Union, got {other:?}"),
    }
}

#[test]
fn non_null_type_no_null() {
    let ty = PhpType::named(atom("User"));
    assert!(ty.non_null_type().is_none());
}

#[test]
fn non_null_type_bare_null() {
    let ty = PhpType::null();
    assert!(ty.non_null_type().is_none());
}

// ─── all_members_scalar tests ───────────────────────────────────────────

#[test]
fn all_members_scalar_int() {
    assert!(PhpType::int().all_members_scalar());
}

#[test]
fn all_members_scalar_string_or_null() {
    assert!(PhpType::parse("string|null").all_members_scalar());
}

#[test]
fn all_members_scalar_nullable_int() {
    assert!(PhpType::parse("?int").all_members_scalar());
}

#[test]
fn all_members_scalar_class() {
    assert!(!PhpType::named(atom("User")).all_members_scalar());
}

#[test]
fn all_members_scalar_class_or_null() {
    assert!(!PhpType::parse("User|null").all_members_scalar());
}

#[test]
fn all_members_scalar_mixed_union() {
    assert!(!PhpType::parse("int|User").all_members_scalar());
}

// ─── intersection_members tests ─────────────────────────────────────────

#[test]
fn intersection_members_of_intersection() {
    let ty = PhpType::parse("Countable&Traversable");
    let members = ty.intersection_members();
    assert_eq!(members.len(), 2);
}

#[test]
fn intersection_members_of_non_intersection() {
    let ty = PhpType::named(atom("User"));
    let members = ty.intersection_members();
    assert_eq!(members.len(), 1);
    assert_eq!(*members[0], PhpType::named(atom("User")));
}

// ─── resolve_names tests ────────────────────────────────────────────────

#[test]
fn resolve_names_simple_class() {
    let ty = PhpType::named(atom("User"));
    let resolved = ty.resolve_names(&|name| format!("App\\Models\\{}", name));
    assert_eq!(resolved.to_string(), "App\\Models\\User");
}

#[test]
fn resolve_names_scalar_untouched() {
    let ty = PhpType::int();
    let resolved = ty.resolve_names(&|name| format!("App\\{}", name));
    assert_eq!(resolved.to_string(), "int");
}

#[test]
fn resolve_names_union() {
    let ty = PhpType::parse("User|null");
    let resolved = ty.resolve_names(&|name| format!("App\\{}", name));
    assert_eq!(resolved.to_string(), "App\\User|null");
}

#[test]
fn resolve_names_generic() {
    let ty = PhpType::parse("Collection<int, User>");
    let resolved = ty.resolve_names(&|name| format!("App\\{}", name));
    assert_eq!(resolved.to_string(), "App\\Collection<int, App\\User>");
}

#[test]
fn resolve_names_nullable() {
    let ty = PhpType::parse("?User");
    let resolved = ty.resolve_names(&|name| format!("App\\{}", name));
    assert_eq!(resolved.to_string(), "?App\\User");
}

#[test]
fn resolve_names_array_shape() {
    let ty = PhpType::parse("array{name: string, user: User}");
    let resolved = ty.resolve_names(&|name| format!("App\\{}", name));
    assert_eq!(resolved.to_string(), "array{name: string, user: App\\User}");
}

#[test]
fn resolve_names_callable() {
    let ty = PhpType::parse("callable(User): Response");
    let resolved = ty.resolve_names(&|name| format!("App\\{}", name));
    assert_eq!(resolved.to_string(), "callable(App\\User): App\\Response");
}

#[test]
fn resolve_names_keyword_types_untouched() {
    // All of these should pass through without calling the resolver.
    for kw in &[
        "self",
        "static",
        "parent",
        "$this",
        "mixed",
        "void",
        "never",
        "class-string",
        "key-of",
        "value-of",
        "callable",
        "iterable",
        "positive-int",
        "non-empty-string",
        "array-key",
    ] {
        let ty = PhpType::named(atom(kw));
        let resolved = ty.resolve_names(&|name| panic!("should not resolve {}", name));
        assert_eq!(resolved.to_string(), *kw);
    }
}

#[test]
fn resolve_names_class_string_inner() {
    let ty = PhpType::parse("class-string<User>");
    let resolved = ty.resolve_names(&|name| format!("App\\{}", name));
    assert_eq!(resolved.to_string(), "class-string<App\\User>");
}

#[test]
fn resolve_names_intersection() {
    let ty = PhpType::parse("Countable&Traversable");
    let resolved = ty.resolve_names(&|name| format!("App\\{}", name));
    assert_eq!(resolved.to_string(), "App\\Countable&App\\Traversable");
}

// ─── shorten tests ──────────────────────────────────────────────────────

#[test]
fn shorten_plain_class() {
    let ty = PhpType::named(atom("App\\Models\\User"));
    assert_eq!(ty.shorten().to_string(), "User");
}

#[test]
fn shorten_already_short() {
    let ty = PhpType::named(atom("User"));
    assert_eq!(ty.shorten().to_string(), "User");
}

#[test]
fn shorten_scalar() {
    let ty = PhpType::string();
    assert_eq!(ty.shorten().to_string(), "string");
}

#[test]
fn shorten_union() {
    let ty = PhpType::parse("App\\Models\\User|null");
    assert_eq!(ty.shorten().to_string(), "User|null");
}

#[test]
fn shorten_keeps_classes_sharing_a_short_name_apart() {
    let ty = PhpType::parse("class-string<App\\C>|class-string<App\\D>|class-string<Other\\C>");
    assert_eq!(
        ty.shorten().to_string(),
        "class-string<\\App\\C>|class-string<D>|class-string<\\Other\\C>"
    );
}

#[test]
fn shorten_keeps_global_and_namespaced_class_apart() {
    let ty = PhpType::parse("Collection<int, \\Collection>|App\\Collection");
    assert_eq!(
        ty.shorten().to_string(),
        "\\Collection<int, \\Collection>|\\App\\Collection"
    );
}

#[test]
fn shorten_same_class_repeated_stays_short() {
    let ty = PhpType::parse("App\\User|array<App\\User>");
    assert_eq!(ty.shorten().to_string(), "User|array<User>");
}

#[test]
fn shorten_generic() {
    let ty = PhpType::parse("array<int, App\\Models\\User>");
    assert_eq!(ty.shorten().to_string(), "array<int, User>");
}

#[test]
fn shorten_nullable() {
    let ty = PhpType::parse("?App\\Models\\User");
    assert_eq!(ty.shorten().to_string(), "?User");
}

#[test]
fn shorten_callable() {
    let ty = PhpType::parse("callable(App\\Models\\User): App\\Http\\Response");
    assert_eq!(ty.shorten().to_string(), "callable(User): Response");
}

#[test]
fn shorten_class_string() {
    let ty = PhpType::parse("class-string<App\\Models\\User>");
    assert_eq!(ty.shorten().to_string(), "class-string<User>");
}

#[test]
fn shorten_intersection() {
    let ty = PhpType::parse("App\\Contracts\\Countable&App\\Contracts\\Traversable");
    assert_eq!(ty.shorten().to_string(), "Countable&Traversable");
}

#[test]
fn shorten_array_shape() {
    let ty = PhpType::parse("array{name: string, user: App\\Models\\User}");
    assert_eq!(ty.shorten().to_string(), "array{name: string, user: User}");
}

// ─── is_scalar tests ────────────────────────────────────────────────────

#[test]
fn is_scalar_keywords() {
    assert!(PhpType::int().is_scalar());
    assert!(PhpType::string().is_scalar());
    assert!(PhpType::bool().is_scalar());
    assert!(PhpType::float().is_scalar());
    assert!(!PhpType::mixed().is_scalar());
    assert!(PhpType::void().is_scalar());
    assert!(PhpType::null().is_scalar());
    assert!(PhpType::array().is_scalar());
    assert!(PhpType::callable().is_scalar());
    assert!(PhpType::iterable().is_scalar());
}

#[test]
fn is_scalar_class_is_not() {
    assert!(!PhpType::named(atom("User")).is_scalar());
    assert!(!PhpType::named(atom("App\\Models\\User")).is_scalar());
}

#[test]
fn is_scalar_generic_array() {
    assert!(PhpType::parse("array<int, string>").is_scalar());
}

#[test]
fn is_scalar_generic_class() {
    assert!(!PhpType::parse("Collection<int, User>").is_scalar());
}

#[test]
fn is_scalar_nullable_scalar() {
    assert!(PhpType::parse("?int").is_scalar());
}

#[test]
fn is_scalar_nullable_class() {
    assert!(!PhpType::parse("?User").is_scalar());
}

// ─── is_array_like tests ────────────────────────────────────────────────

#[test]
fn is_array_like_named() {
    assert!(PhpType::array().is_array_like());
    assert!(PhpType::named(atom("list")).is_array_like());
    assert!(PhpType::iterable().is_array_like());
    assert!(PhpType::named(atom("non-empty-array")).is_array_like());
    assert!(PhpType::named(atom("non-empty-list")).is_array_like());
}

#[test]
fn is_array_like_generic() {
    assert!(PhpType::parse("array<int, string>").is_array_like());
    assert!(PhpType::parse("list<User>").is_array_like());
    assert!(PhpType::parse("non-empty-array<string, int>").is_array_like());
}

#[test]
fn is_array_like_slice() {
    assert!(PhpType::parse("User[]").is_array_like());
    assert!(PhpType::parse("int[]").is_array_like());
}

#[test]
fn is_array_like_shape() {
    assert!(PhpType::parse("array{name: string}").is_array_like());
}

#[test]
fn is_array_like_nullable() {
    assert!(PhpType::parse("?array").is_array_like());
    assert!(PhpType::parse("?list<User>").is_array_like());
}

#[test]
fn is_array_like_non_array() {
    assert!(!PhpType::string().is_array_like());
    assert!(!PhpType::int().is_array_like());
    assert!(!PhpType::named(atom("User")).is_array_like());
    assert!(!PhpType::null().is_array_like());
    assert!(!PhpType::parse("Collection<int, User>").is_array_like());
}

// ─── base_name tests ────────────────────────────────────────────────────

#[test]
fn base_name_simple_class() {
    assert_eq!(
        PhpType::named(atom("App\\Models\\User")).base_name(),
        Some("App\\Models\\User")
    );
}

#[test]
fn base_name_strips_leading_backslash() {
    assert_eq!(
        PhpType::named(atom("\\App\\Models\\User")).base_name(),
        Some("App\\Models\\User")
    );
}

#[test]
fn base_name_generic_strips_leading_backslash() {
    assert_eq!(
        PhpType::generic("\\Collection", vec![PhpType::named(atom("User"))]).base_name(),
        Some("Collection")
    );
}

#[test]
fn base_name_nullable_strips_leading_backslash() {
    assert_eq!(
        PhpType::nullable(PhpType::named(atom("\\User"))).base_name(),
        Some("User")
    );
}

#[test]
fn base_name_generic_class() {
    assert_eq!(
        PhpType::parse("Collection<int, User>").base_name(),
        Some("Collection")
    );
}

#[test]
fn base_name_scalar_returns_none() {
    assert_eq!(PhpType::int().base_name(), None);
}

#[test]
fn base_name_nullable_class() {
    assert_eq!(PhpType::parse("?User").base_name(), Some("User"));
}

#[test]
fn base_name_union_returns_none() {
    assert_eq!(PhpType::parse("User|null").base_name(), None);
}

// ─── union_members tests ────────────────────────────────────────────────

#[test]
fn union_members_of_union() {
    let ty = PhpType::parse("int|string|null");
    let members = ty.union_members();
    assert_eq!(members.len(), 3);
}

#[test]
fn union_members_of_non_union() {
    let ty = PhpType::named(atom("User"));
    let members = ty.union_members();
    assert_eq!(members.len(), 1);
    assert_eq!(*members[0], PhpType::named(atom("User")));
}

// ─── equivalent tests ───────────────────────────────────────────────────

#[test]
fn equivalent_identical() {
    let a = PhpType::named(atom("User"));
    let b = PhpType::named(atom("User"));
    assert!(a.equivalent(&b));
}

#[test]
fn equivalent_fqn_vs_short() {
    let a = PhpType::named(atom("App\\Models\\User"));
    let b = PhpType::named(atom("User"));
    assert!(a.equivalent(&b));
}

#[test]
fn equivalent_nullable() {
    let a = PhpType::parse("?App\\Models\\User");
    let b = PhpType::parse("?User");
    assert!(a.equivalent(&b));
}

#[test]
fn equivalent_union_reordered() {
    let a = PhpType::parse("App\\Models\\User|null");
    let b = PhpType::parse("null|User");
    assert!(a.equivalent(&b));
}

#[test]
fn equivalent_generic() {
    let a = PhpType::parse("array<int, App\\Models\\User>");
    let b = PhpType::parse("array<int, User>");
    assert!(a.equivalent(&b));
}

#[test]
fn equivalent_nullable_vs_union_with_null() {
    // `?string` is semantically identical to `string|null`
    let a = PhpType::parse("?string");
    let b = PhpType::parse("string|null");
    assert!(a.equivalent(&b));
    assert!(b.equivalent(&a));
}

#[test]
fn equivalent_nullable_vs_null_first_union() {
    // `?callable` is semantically identical to `null|callable`
    let a = PhpType::parse("?callable");
    let b = PhpType::parse("null|callable");
    assert!(a.equivalent(&b));
}

#[test]
fn equivalent_nullable_vs_three_member_union_not_equal() {
    // `?Foo` is NOT equivalent to `Foo|Bar|null` (different arity)
    let a = PhpType::parse("?Foo");
    let b = PhpType::parse("Foo|Bar|null");
    assert!(!a.equivalent(&b));
}

#[test]
fn equivalent_different_types() {
    let a = PhpType::named(atom("User"));
    let b = PhpType::named(atom("Post"));
    assert!(!a.equivalent(&b));
}

// ── replace_self ────────────────────────────────────────────

#[test]
fn replace_self_named() {
    let ty = PhpType::parse("self");
    assert_eq!(ty.replace_self("App\\User").to_string(), "App\\User");
}

#[test]
fn replace_self_static() {
    let ty = PhpType::parse("static");
    assert_eq!(
        ty.replace_self("App\\User").to_string(),
        "static(App\\User)"
    );
}

#[test]
fn replace_self_this() {
    let ty = PhpType::parse("$this");
    assert_eq!(ty.replace_self("App\\User").to_string(), "$this(App\\User)");
}

#[test]
fn replace_self_in_union() {
    let ty = PhpType::parse("self|null");
    let replaced = ty.replace_self("App\\User");
    assert_eq!(replaced.to_string(), "App\\User|null");
}

#[test]
fn replace_self_in_generic() {
    let ty = PhpType::parse("Collection<int, static>");
    let replaced = ty.replace_self("App\\User");
    assert_eq!(replaced.to_string(), "Collection<int, static(App\\User)>");
}

#[test]
fn replace_self_no_keywords_unchanged() {
    let ty = PhpType::parse("string");
    assert_eq!(ty.replace_self("App\\User").to_string(), "string");
}

#[test]
fn replace_self_nullable() {
    let ty = PhpType::parse("?self");
    assert_eq!(ty.replace_self("App\\User").to_string(), "?App\\User");
}

#[test]
fn replace_self_class_name_unchanged() {
    let ty = PhpType::parse("Collection<int, User>");
    assert_eq!(
        ty.replace_self("App\\Post").to_string(),
        "Collection<int, User>"
    );
}

#[test]
fn replace_self_intersection() {
    let ty = PhpType::parse("self&JsonSerializable");
    let replaced = ty.replace_self("App\\User");
    assert_eq!(replaced.to_string(), "App\\User&JsonSerializable");
}

// ── replace_bare_self ───────────────────────────────────────

#[test]
fn replace_bare_self_in_shapes_and_callables() {
    let ty = PhpType::parse("object{foo: self, bar: static}|array{list<self>}|Closure(self): self");
    assert!(ty.contains_bare_self());
    assert_eq!(
        ty.replace_bare_self("App\\User").to_string(),
        "object{foo: App\\User, bar: static}|array{list<App\\User>}|(Closure(App\\User): App\\User)"
    );
}

// ── replace_self_bound ──────────────────────────────────────

#[test]
fn a_fixed_call_target_collapses_static_and_this() {
    // `App\User::create()` pins the class, so there is no late static
    // binding left to carry.
    for keyword in ["static", "$this", "self"] {
        assert_eq!(
            PhpType::parse(keyword)
                .replace_self_bound("App\\User", None)
                .to_string(),
            "App\\User",
            "`{keyword}` should collapse at a fixed call target"
        );
    }
}

#[test]
fn a_forwarding_call_binds_static_over_the_calling_class() {
    // `parent::create()` in `Child extends User` reads the annotation off
    // `User` but still resolves `static` to `Child`.
    let ty = PhpType::parse("static");
    assert_eq!(
        ty.replace_self_bound("App\\User", Some("App\\Child"))
            .to_string(),
        "static(App\\Child)"
    );
}

#[test]
fn self_stays_invariant_through_a_forwarding_call() {
    // `self` names the declaring class whatever the call forwards.
    let ty = PhpType::parse("self");
    assert_eq!(
        ty.replace_self_bound("App\\User", Some("App\\Child"))
            .to_string(),
        "App\\User"
    );
}

#[test]
fn a_fixed_call_target_collapses_a_bound_from_an_earlier_hop() {
    let ty = PhpType::generic("array", vec![PhpType::static_type(atom("App\\Child"))]);
    assert_eq!(
        ty.replace_self_bound("App\\User", None).to_string(),
        "array<App\\Child>"
    );
}

#[test]
fn a_forwarding_call_reaches_nested_keywords() {
    let ty = PhpType::parse("list<static>|null");
    assert_eq!(
        ty.replace_self_bound("App\\User", Some("App\\Child"))
            .to_string(),
        "list<static(App\\Child)>|null"
    );
}

/// The display form of a bounded late-static type is the only spelling it has,
/// so it has to read back as the same type: dropping the bound would turn a
/// value whose class is known into an unresolved `static` keyword.
#[test]
fn a_bounded_late_static_type_round_trips_through_parse() {
    for ty in [
        PhpType::static_type(atom("App\\Foo")),
        PhpType::this_type(atom("App\\Foo")),
        PhpType::static_type(atom("Foo")),
    ] {
        assert_eq!(PhpType::parse(&ty.to_string()), ty);
    }

    // A bound nested inside a larger type has to survive too: `replace_self_bound`
    // reaches into generic arguments, unions, and callable signatures.
    for nested in [
        "list<static(App\\Foo)>|null",
        "array<string, $this(App\\Foo)>",
        "Closure(static(App\\Foo)): $this(App\\Bar)",
        "static(App\\Foo)|static(App\\Bar)",
    ] {
        assert_eq!(PhpType::parse(nested).to_string(), nested);
    }

    // A bound with type arguments keeps them, a late-bound one among them too.
    let generic = PhpType::static_of(&PhpType::parse("App\\Foo<int, string>"));
    assert_eq!(generic.to_string(), "static(App\\Foo<int, string>)");
    assert_eq!(PhpType::parse(&generic.to_string()), generic);
    for nested in [
        "$this(App\\Foo<int>)",
        "static(App\\Foo<T, static(App\\Foo<U, mixed>)>)",
        "list<static(App\\Foo<array<int, string>>)>|null",
    ] {
        assert_eq!(PhpType::parse(nested).to_string(), nested);
    }

    // An unbounded `static` keeps its keyword meaning, and text that merely
    // looks like a call is not mistaken for a bound.
    assert!(!matches!(
        PhpType::parse("static").kind(),
        TypeKind::StaticType(..)
    ));
    for not_a_bound in ["static(int)", "static()", "count($items)", "strlen(...)"] {
        assert!(
            !matches!(
                PhpType::parse(not_a_bound).kind(),
                TypeKind::StaticType(..) | TypeKind::ThisType(..)
            ),
            "{not_a_bound} is not a bounded late-static type"
        );
    }
}

/// A late-bound class's type arguments are part of the type, so template
/// substitution reaches them and the result stays late bound.
#[test]
fn a_late_bound_class_substitutes_its_type_arguments() {
    let ty = PhpType::parse("static(App\\Foo<T, list<U>>)");
    let subs: std::collections::HashMap<String, PhpType> = [
        ("T".to_string(), PhpType::parse("int")),
        ("U".to_string(), PhpType::parse("string")),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        ty.substitute(&subs).to_string(),
        "static(App\\Foo<int, list<string>>)"
    );
    assert!(ty.references_any_template_param(&["U".to_string()]));
    assert!(ty.is_subtype_of(&PhpType::parse("App\\Foo<T, list<U>>")));
}

// ── resolve_self_refs ───────────────────────────────────────

#[test]
fn resolve_self_refs_bare() {
    let ty = PhpType::parse("self");
    assert_eq!(
        ty.resolve_self_refs("App\\Cat", None).to_string(),
        "App\\Cat"
    );
}

#[test]
fn resolve_self_refs_in_array_element() {
    // `self[]` inside an array must be resolved to the concrete class.
    // Regression: `resolve_names` treats `self` as a keyword and skips
    // it, so array/generic element `self` was left unresolved.
    let ty = PhpType::parse("self[]");
    let resolved = ty.resolve_self_refs("App\\Cat", None);
    assert_eq!(resolved, PhpType::parse("App\\Cat[]"));
}

#[test]
fn resolve_self_refs_static_in_generic() {
    let ty = PhpType::parse("array<static>");
    let resolved = ty.resolve_self_refs("App\\Cat", None);
    assert_eq!(
        resolved,
        PhpType::generic("array", vec![PhpType::static_type(atom("App\\Cat"))])
    );
}

#[test]
fn resolve_self_refs_parent() {
    let ty = PhpType::parse("parent[]");
    let resolved = ty.resolve_self_refs("App\\Cat", Some("App\\Animal"));
    assert_eq!(resolved, PhpType::parse("App\\Animal[]"));
}

#[test]
fn resolve_self_refs_parent_without_parent_class_unchanged() {
    let ty = PhpType::parse("parent");
    assert_eq!(ty.resolve_self_refs("App\\Cat", None).to_string(), "parent");
}

#[test]
fn resolve_self_refs_leaves_other_classes_alone() {
    let ty = PhpType::parse("Other[]");
    let resolved = ty.resolve_self_refs("App\\Cat", None);
    assert_eq!(resolved, PhpType::parse("Other[]"));
}

// ── extract_class_names (recursive) ─────────────────────────

#[test]
fn extract_class_names_simple() {
    let names = PhpType::parse("User").extract_class_names();
    assert_eq!(names, vec!["User"]);
}

#[test]
fn extract_class_names_scalar() {
    let names = PhpType::parse("int").extract_class_names();
    assert!(names.is_empty());
}

#[test]
fn extract_class_names_union() {
    let names = PhpType::parse("User|Admin|null").extract_class_names();
    assert_eq!(names, vec!["User", "Admin"]);
}

#[test]
fn extract_class_names_generic_recurses() {
    let names = PhpType::parse("Collection<int, User>").extract_class_names();
    assert_eq!(names, vec!["Collection", "User"]);
}

#[test]
fn extract_class_names_callable() {
    let names = PhpType::parse("Closure(User): Admin").extract_class_names();
    assert_eq!(names, vec!["User", "Admin"]);
}

#[test]
fn extract_class_names_nullable() {
    let names = PhpType::parse("?User").extract_class_names();
    assert_eq!(names, vec!["User"]);
}

#[test]
fn extract_class_names_no_duplicates() {
    let names = PhpType::parse("User|User").extract_class_names();
    assert_eq!(names, vec!["User"]);
}

// ── top_level_class_names ───────────────────────────────────

#[test]
fn top_level_class_names_simple() {
    let names = PhpType::parse("User").top_level_class_names();
    assert_eq!(names, vec!["User"]);
}

#[test]
fn top_level_class_names_generic_base_only() {
    let names = PhpType::parse("Collection<int, User>").top_level_class_names();
    assert_eq!(names, vec!["Collection"]);
}

#[test]
fn top_level_class_names_union() {
    let names = PhpType::parse("User|Admin").top_level_class_names();
    assert_eq!(names, vec!["User", "Admin"]);
}

#[test]
fn top_level_class_names_nullable() {
    let names = PhpType::parse("?User").top_level_class_names();
    assert_eq!(names, vec!["User"]);
}

#[test]
fn top_level_class_names_union_with_null() {
    let names = PhpType::parse("User|null").top_level_class_names();
    assert_eq!(names, vec!["User"]);
}

#[test]
fn top_level_class_names_scalar_excluded() {
    assert!(PhpType::parse("string").top_level_class_names().is_empty());
    let names = PhpType::parse("string|int").top_level_class_names();
    assert!(names.is_empty());
}

#[test]
fn top_level_class_names_void_excluded() {
    let names = PhpType::parse("void").top_level_class_names();
    assert!(names.is_empty());
}

#[test]
fn top_level_class_names_mixed_union() {
    let names = PhpType::parse("string|User|int|Admin|null").top_level_class_names();
    assert_eq!(names, vec!["User", "Admin"]);
}

#[test]
fn top_level_class_names_array_of_class() {
    let names = PhpType::parse("User[]").top_level_class_names();
    assert_eq!(names, vec!["User"]);
}

#[test]
fn top_level_class_names_array_shape_excluded() {
    let names = PhpType::parse("array{name: string}").top_level_class_names();
    assert!(names.is_empty());
}

#[test]
fn top_level_class_names_intersection() {
    let names = PhpType::parse("User&JsonSerializable").top_level_class_names();
    assert_eq!(names, vec!["User", "JsonSerializable"]);
}

#[test]
fn top_level_class_names_fqn() {
    let names = PhpType::parse("\\App\\Models\\User").top_level_class_names();
    assert_eq!(names, vec!["\\App\\Models\\User"]);
}

// ── substitute ──────────────────────────────────────────────────

fn make_subs(pairs: &[(&str, &str)]) -> std::collections::HashMap<String, PhpType> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), PhpType::parse(v)))
        .collect()
}

#[test]
fn substitute_named_match() {
    let ty = PhpType::parse("TValue");
    let result = ty.substitute(&make_subs(&[("TValue", "User")]));
    assert_eq!(result.to_string(), "User");
}

#[test]
fn substitute_named_no_match() {
    let ty = PhpType::parse("SomeClass");
    let result = ty.substitute(&make_subs(&[("TValue", "User")]));
    assert_eq!(result.to_string(), "SomeClass");
}

#[test]
fn substitute_generic() {
    let ty = PhpType::parse("Collection<TKey, TValue>");
    let subs = make_subs(&[("TKey", "int"), ("TValue", "User")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "Collection<int, User>");
}

#[test]
fn substitute_generic_base_is_template() {
    let ty = PhpType::parse("TContainer<int>");
    let subs = make_subs(&[("TContainer", "Collection")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "Collection<int>");
}

#[test]
fn substitute_union() {
    let ty = PhpType::parse("TValue|null");
    let subs = make_subs(&[("TValue", "User")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "User|null");
}

#[test]
fn substitute_intersection() {
    let ty = PhpType::parse("TFirst&TSecond");
    let subs = make_subs(&[("TFirst", "Countable"), ("TSecond", "Iterator")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "Countable&Iterator");
}

#[test]
fn substitute_object_shape_key_takes_the_literal_bound_to_it() {
    let ty = PhpType::parse("TModel&object{TAccessor: TPivot}");
    let subs = make_subs(&[
        ("TModel", "Role"),
        ("TAccessor", "'membership'"),
        ("TPivot", "Pivot"),
    ]);
    assert_eq!(
        ty.substitute(&subs).to_string(),
        "Role&object{membership: Pivot}"
    );
}

#[test]
fn substitute_object_shape_key_handed_on_to_another_template() {
    let ty = PhpType::parse("object{TAccessor: Pivot}");
    let subs = make_subs(&[("TAccessor", "TNewAccessor")]);
    assert_eq!(
        ty.substitute(&subs).to_string(),
        "object{TNewAccessor: Pivot}"
    );
}

#[test]
fn substitute_object_shape_key_bound_wider_than_a_literal_drops_out() {
    let ty = PhpType::parse("Role&object{TAccessor: Pivot}");
    for bound in ["string", "'a'|'b'"] {
        let subs = make_subs(&[("TAccessor", bound)]);
        assert_eq!(ty.substitute(&subs).to_string(), "Role", "bound to {bound}");
    }
    let ty = PhpType::parse("Role&object{TAccessor: Pivot, id: int}");
    let subs = make_subs(&[("TAccessor", "string")]);
    assert_eq!(ty.substitute(&subs).to_string(), "Role&object{id: int}");
}

#[test]
fn substitute_intersection_keeps_the_narrower_scalar() {
    let ty = PhpType::parse("TFirst&TSecond");
    let subs = make_subs(&[("TFirst", "string"), ("TSecond", "lowercase-string")]);
    assert_eq!(ty.substitute(&subs).to_string(), "lowercase-string");
    let subs = make_subs(&[("TFirst", "string"), ("TSecond", "'foo'")]);
    assert_eq!(ty.substitute(&subs).to_string(), "'foo'");
    let subs = make_subs(&[
        ("TFirst", "lowercase-string"),
        ("TSecond", "non-falsy-string"),
    ]);
    assert_eq!(
        ty.substitute(&subs).to_string(),
        "lowercase-string&non-falsy-string"
    );
}

#[test]
fn substitute_union_keeps_the_wider_scalar() {
    let ty = PhpType::parse("T|non-empty-string");
    let subs = make_subs(&[("T", "non-falsy-string")]);
    assert_eq!(ty.substitute(&subs).to_string(), "non-empty-string");
    let subs = make_subs(&[("T", "int")]);
    assert_eq!(ty.substitute(&subs).to_string(), "int|non-empty-string");
    let ty = PhpType::parse("C|object");
    let subs = make_subs(&[("C", "Svc")]);
    assert_eq!(ty.substitute(&subs).to_string(), "Svc|object");
}

#[test]
fn simplified_intersection_drops_a_member_another_narrows() {
    let ty = PhpType::parse("string&'foo'");
    assert_eq!(ty.simplified().to_string(), "'foo'");
    let ty = PhpType::parse("Countable&Iterator");
    assert_eq!(ty.simplified().to_string(), "Countable&Iterator");
}

#[test]
fn intersection_is_subtype_of_an_intersection_of_fewer_members() {
    let narrower = PhpType::parse("lowercase-string&non-empty-string&numeric-string");
    let wider = PhpType::parse("lowercase-string&non-empty-string");
    assert!(narrower.is_subtype_of(&wider));
    assert!(!wider.is_subtype_of(&narrower));
}

#[test]
fn substitute_nullable() {
    let ty = PhpType::parse("?TValue");
    let subs = make_subs(&[("TValue", "User")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "?User");
}

#[test]
fn substitute_array_shorthand() {
    let ty = PhpType::parse("TValue[]");
    let subs = make_subs(&[("TValue", "User")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "array<User>");
}

#[test]
fn substitute_array_shape() {
    let ty = PhpType::parse("array{name: TValue, age: int}");
    let subs = make_subs(&[("TValue", "string")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "array{name: string, age: int}");
}

#[test]
fn substitute_object_shape() {
    let ty = PhpType::parse("object{item: TValue}");
    let subs = make_subs(&[("TValue", "User")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "object{item: User}");
}

#[test]
fn substitute_callable() {
    let ty = PhpType::parse("Closure(TParam): TReturn");
    let subs = make_subs(&[("TParam", "int"), ("TReturn", "string")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "Closure(int): string");
}

#[test]
fn substitute_callable_no_return() {
    let ty = PhpType::parse("callable(TParam)");
    let subs = make_subs(&[("TParam", "User")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "callable(User)");
}

#[test]
fn substitute_class_string() {
    let ty = PhpType::parse("class-string<T>");
    let subs = make_subs(&[("T", "User")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "class-string<User>");
}

#[test]
fn substitute_key_of() {
    let ty = PhpType::parse("key-of<T>");
    let subs = make_subs(&[("T", "array<string, int>")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "string");
}

#[test]
fn substitute_value_of() {
    let ty = PhpType::parse("value-of<T>");
    let subs = make_subs(&[("T", "array<string, User>")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "User");
}

#[test]
fn substitute_nested_generic() {
    let ty = PhpType::parse("Collection<int, Promise<TValue>>");
    let subs = make_subs(&[("TValue", "User")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "Collection<int, Promise<User>>");
}

#[test]
fn substitute_empty_subs_unchanged() {
    let ty = PhpType::parse("Collection<int, User>");
    let subs: std::collections::HashMap<String, PhpType> = std::collections::HashMap::new();
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "Collection<int, User>");
}

#[test]
fn substitute_scalar_unchanged() {
    let ty = PhpType::parse("int");
    let subs = make_subs(&[("TValue", "User")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "int");
}

#[test]
fn substitute_literal_unchanged() {
    let ty = PhpType::parse("42");
    let subs = make_subs(&[("42", "User")]);
    // Literal nodes are not substituted (only Named nodes are).
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "42");
}

#[test]
fn substitute_conditional() {
    let ty = PhpType::parse("($x is T ? TTrue : TFalse)");
    let subs = make_subs(&[("T", "string"), ("TTrue", "User"), ("TFalse", "null")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "$x is string ? User : null");
}

#[test]
fn substitute_complex_real_world() {
    // Simulates resolving `Generator<TKey, TValue, TSend, TReturn>`
    // with concrete types.
    let ty = PhpType::parse("Generator<TKey, TValue, TSend, TReturn>");
    let subs = make_subs(&[
        ("TKey", "int"),
        ("TValue", "User"),
        ("TSend", "mixed"),
        ("TReturn", "void"),
    ]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "Generator<int, User, mixed, void>");
}

#[test]
fn substitute_replacement_is_complex_type() {
    // When a template param is replaced with a union type.
    let ty = PhpType::parse("array<int, TValue>");
    let subs = make_subs(&[("TValue", "string|int")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "array<int, string|int>");
}

#[test]
fn substitute_union_flattens_nested() {
    // When a union member is replaced with another union.
    let ty = PhpType::parse("TValue|null");
    let subs = make_subs(&[("TValue", "string|int")]);
    let result = ty.substitute(&subs);
    // Should flatten to a single union, not `(string|int)|null`.
    match result.kind() {
        TypeKind::Union(members) => assert_eq!(members.len(), 3),
        other => panic!("expected Union, got: {other:?}"),
    }
}

#[test]
fn substitute_index_access() {
    let ty = PhpType::parse("T[K]");
    let subs = make_subs(&[("T", "array<string, int>"), ("K", "string")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "int");
}

#[test]
fn substitute_interface_string() {
    let ty = PhpType::parse("interface-string<T>");
    let subs = make_subs(&[("T", "Countable")]);
    let result = ty.substitute(&subs);
    assert_eq!(result.to_string(), "interface-string<Countable>");
}

// ─── callable_param_types tests ─────────────────────────────────────────

#[test]
fn callable_param_types_on_callable() {
    let ty = PhpType::parse("callable(int, string): bool");
    let params = ty.callable_param_types().unwrap();
    assert_eq!(params.len(), 2);
    assert_eq!(params[0].type_hint, PhpType::int());
    assert_eq!(params[1].type_hint, PhpType::string());
}

#[test]
fn callable_param_types_nullable_callable() {
    let ty = PhpType::parse("?Closure(int): void");
    let params = ty.callable_param_types().unwrap();
    assert_eq!(params.len(), 1);
    assert_eq!(params[0].type_hint, PhpType::int());
}

#[test]
fn callable_param_types_union_with_callable() {
    let ty = PhpType::parse("Closure(string, int): void|null");
    let params = ty.callable_param_types().unwrap();
    assert_eq!(params.len(), 2);
    assert_eq!(params[0].type_hint, PhpType::string());
    assert_eq!(params[1].type_hint, PhpType::int());
}

#[test]
fn callable_param_types_non_callable() {
    let ty = PhpType::int();
    assert!(ty.callable_param_types().is_none());
}

// ─── callable_return_type tests ─────────────────────────────────────────

#[test]
fn callable_return_type_with_return() {
    let ty = PhpType::parse("callable(int): User");
    let ret = ty.callable_return_type().unwrap();
    assert_eq!(*ret, PhpType::named(atom("User")));
}

#[test]
fn callable_return_type_without_return() {
    let ty = PhpType::callable_spec("callable", vec![], None);
    assert!(ty.callable_return_type().is_none());
}

#[test]
fn callable_return_type_nullable_callable() {
    let ty = PhpType::parse("?Closure(string): User");
    let ret = ty.callable_return_type().unwrap();
    assert_eq!(*ret, PhpType::named(atom("User")));
}

#[test]
fn callable_return_type_union_with_callable() {
    let ty = PhpType::parse("Closure(int): Response|null");
    let ret = ty.callable_return_type().unwrap();
    assert_eq!(*ret, PhpType::named(atom("Response")));
}

#[test]
fn callable_return_type_non_callable() {
    let ty = PhpType::string();
    assert!(ty.callable_return_type().is_none());
}

// ─── generator_send_type tests ──────────────────────────────────────────

#[test]
fn generator_send_type_full_generator() {
    let ty = PhpType::parse("Generator<int, string, MyClass, void>");
    let send = ty.generator_send_type().unwrap();
    assert_eq!(*send, PhpType::named(atom("MyClass")));
}

#[test]
fn generator_send_type_scalar() {
    let ty = PhpType::parse("Generator<int, string, int, void>");
    let send = ty.generator_send_type().unwrap();
    assert_eq!(*send, PhpType::int());
}

#[test]
fn generator_send_type_fewer_than_three_params() {
    let ty = PhpType::parse("Generator<int, string>");
    assert!(ty.generator_send_type().is_none());
}

#[test]
fn generator_send_type_non_generator() {
    let ty = PhpType::named(atom("Collection"));
    assert!(ty.generator_send_type().is_none());
}

#[test]
fn generator_send_type_nullable_generator() {
    let ty = PhpType::parse("?Generator<int, string, MyClass, void>");
    let send = ty.generator_send_type().unwrap();
    assert_eq!(*send, PhpType::named(atom("MyClass")));
}

// ── Subtype checking tests ──────────────────────────────────────────

mod subtype_tests {
    use super::*;

    // ── Reflexivity ─────────────────────────────────────────────────

    #[test]
    fn subtype_reflexive_named() {
        let t = PhpType::int();
        assert!(t.is_subtype_of(&t));
    }

    #[test]
    fn subtype_reflexive_generic() {
        let t = PhpType::parse("array<int, string>");
        assert!(t.is_subtype_of(&t));
    }

    // ── Never and mixed ─────────────────────────────────────────────

    #[test]
    fn never_is_subtype_of_everything() {
        let never = PhpType::never();
        assert!(never.is_subtype_of(&PhpType::int()));
        assert!(never.is_subtype_of(&PhpType::string()));
        assert!(never.is_subtype_of(&PhpType::mixed()));
        assert!(never.is_subtype_of(&PhpType::parse("array<int>")));
    }

    #[test]
    fn everything_is_subtype_of_mixed() {
        let mixed = PhpType::mixed();
        assert!(PhpType::int().is_subtype_of(&mixed));
        assert!(PhpType::string().is_subtype_of(&mixed));
        assert!(PhpType::parse("Foo").is_subtype_of(&mixed));
        assert!(PhpType::parse("array<int>").is_subtype_of(&mixed));
    }

    // ── Bool subtypes ───────────────────────────────────────────────

    #[test]
    fn true_is_subtype_of_bool() {
        assert!(PhpType::true_().is_subtype_of(&PhpType::bool()));
    }

    #[test]
    fn false_is_subtype_of_bool() {
        assert!(PhpType::false_().is_subtype_of(&PhpType::bool()));
    }

    #[test]
    fn bool_is_not_subtype_of_true() {
        assert!(!PhpType::bool().is_subtype_of(&PhpType::true_()));
    }

    /// A keyword that names a union fits that union spelled out, which no
    /// one of its members holds alone.
    #[test]
    fn union_keywords_fit_their_spelled_out_union() {
        for (keyword, union) in [
            ("bool", "true|false"),
            ("scalar", "int|string|float|bool"),
            ("scalar", "int|float|string|true|false"),
            ("numeric", "int|float|string"),
        ] {
            assert!(
                PhpType::parse(keyword).is_subtype_of(&PhpType::parse(union)),
                "{keyword} <: {union}"
            );
        }
        assert!(!PhpType::parse("scalar").is_subtype_of(&PhpType::parse("int|string")));
        assert!(!PhpType::parse("bool").is_subtype_of(&PhpType::parse("true|int")));
    }

    // ── Int <: float ────────────────────────────────────────────────

    #[test]
    fn int_is_subtype_of_float() {
        assert!(PhpType::int().is_subtype_of(&PhpType::float()));
    }

    #[test]
    fn float_is_not_subtype_of_int() {
        assert!(!PhpType::float().is_subtype_of(&PhpType::int()));
    }

    // ── Scalar refinements ──────────────────────────────────────────

    #[test]
    fn positive_int_is_subtype_of_int() {
        assert!(PhpType::named(atom("positive-int")).is_subtype_of(&PhpType::int()));
    }

    #[test]
    fn non_empty_string_is_subtype_of_string() {
        assert!(PhpType::named(atom("non-empty-string")).is_subtype_of(&PhpType::string()));
    }

    #[test]
    fn class_string_is_subtype_of_string() {
        assert!(PhpType::named(atom("class-string")).is_subtype_of(&PhpType::string()));
    }

    /// `non-falsy-string` excludes `"0"` on top of the `""` that
    /// `non-empty-string` excludes, so the `non-empty-…` refinements, all of
    /// which are inhabited by `"0"`, stop at `non-empty-string`. The string
    /// kinds that name a PHP symbol carry on: a symbol name can never be
    /// `"0"`.
    #[test]
    fn only_the_string_kinds_that_exclude_zero_are_non_falsy() {
        for name in [
            "non-empty-literal-string",
            "non-empty-lowercase-string",
            "non-empty-uppercase-string",
            "non-empty-string",
        ] {
            let ty = PhpType::named(atom(name));
            assert!(
                ty.is_subtype_of(&PhpType::named(atom("non-empty-string"))),
                "{name} should be a non-empty-string"
            );
            assert!(
                !ty.is_subtype_of(&PhpType::named(atom("non-falsy-string"))),
                "{name} admits \"0\", so it is not a non-falsy-string"
            );
            assert!(
                !ty.is_subtype_of(&PhpType::named(atom("truthy-string"))),
                "{name} admits \"0\", so it is not a truthy-string"
            );
        }

        for name in ["class-string", "callable-string", "enum-string"] {
            assert!(
                PhpType::named(atom(name)).is_subtype_of(&PhpType::named(atom("non-falsy-string"))),
                "{name} names a PHP symbol, which is never \"0\""
            );
        }
    }

    #[test]
    fn list_is_subtype_of_array() {
        assert!(PhpType::named(atom("list")).is_subtype_of(&PhpType::array()));
    }

    #[test]
    fn non_empty_list_is_subtype_of_non_empty_array() {
        assert!(
            PhpType::named(atom("non-empty-list"))
                .is_subtype_of(&PhpType::named(atom("non-empty-array")))
        );
    }

    /// A shape answers the `non-empty-…` and `list` promises from its own
    /// entries: a required key makes it non-empty, and keys running
    /// `0, 1, 2, …` make it a list.
    #[test]
    fn shape_satisfies_the_array_families_its_entries_promise() {
        let is_subtype =
            |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

        assert!(is_subtype("array{name: string}", "non-empty-array"));
        assert!(is_subtype(
            "array{name: string}",
            "non-empty-array<string, string>"
        ));
        assert!(!is_subtype("array{}", "non-empty-array"));
        assert!(!is_subtype("array{}", "non-empty-array<int, string>"));
        // Every entry may be absent, so the shape may be the empty array.
        assert!(!is_subtype("array{name?: string}", "non-empty-array"));

        assert!(is_subtype("array{string, int}", "list<string|int>"));
        assert!(is_subtype("array{0: string, 1: int}", "list"));
        assert!(is_subtype("array{string}", "non-empty-list<string>"));
        assert!(!is_subtype("array{name: string}", "list"));
        // A hole in the sequence is not a list.
        assert!(!is_subtype("array{0: string, 2: int}", "list<string|int>"));
        assert!(!is_subtype("array{0?: string, 1: int}", "list<string|int>"));
    }

    /// A generic array keeps the `list` and `non-empty-…` promises of its
    /// family: a plain `array<int>` may be empty and may have any keys.
    #[test]
    fn generic_array_satisfies_only_the_promises_its_family_makes() {
        let is_subtype =
            |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

        assert!(is_subtype("non-empty-array<int>", "array<int>"));
        assert!(is_subtype("non-empty-list<int>", "non-empty-array<int>"));
        assert!(is_subtype("list<int>", "array<int, int>"));
        assert!(!is_subtype("array<int>", "non-empty-array<int>"));
        assert!(!is_subtype("list<int>", "non-empty-list<int>"));
        assert!(!is_subtype("array<int>", "list<int>"));
        assert!(!is_subtype("array<int, int>", "list<int>"));
    }

    /// A shape is compared by the entries it lists whether it is sealed or
    /// unsealed. `kind()` reads an unsealed one as the generic array it
    /// widens to, which has lost them, so judging it by that array holds a
    /// shape that omits a listed key, or gets its value wrong, to nothing.
    #[test]
    fn a_shape_is_a_subtype_of_an_unsealed_shape_when_it_fits_the_entries_listed() {
        let is_subtype =
            |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

        assert!(is_subtype("array{foo: int}", "array{foo: int, ...}"));
        assert!(is_subtype(
            "array{foo: int, bar: string}",
            "array{foo: int, ...}"
        ));
        assert!(is_subtype("array{foo: int}", "array{foo?: int, ...}"));
        // The key the unsealed shape lists is required, and it is an `int`.
        assert!(!is_subtype("array{bar: string}", "array{foo: int, ...}"));
        assert!(!is_subtype("array{}", "array{foo: int, ...}"));
        assert!(!is_subtype("array{foo: string}", "array{foo: int, ...}"));
        assert!(!is_subtype("array{foo?: int}", "array{foo: int, ...}"));
    }

    /// What the unsealed shape does not list lands in its tail.
    #[test]
    fn the_entries_an_unsealed_shape_does_not_list_have_to_fit_its_tail() {
        let is_subtype =
            |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

        assert!(is_subtype(
            "array{foo: int, bar: int}",
            "array{foo: int, ...<string, int>}"
        ));
        assert!(!is_subtype(
            "array{foo: int, bar: string}",
            "array{foo: int, ...<string, int>}"
        ));
        assert!(!is_subtype(
            "array{foo: int, 5: int}",
            "array{foo: int, ...<string, int>}"
        ));
        assert!(is_subtype(
            "array{foo: int, bar: string}",
            "array{foo: int, ...}"
        ));
        // A listed key is held to its own type and an unlisted one to the
        // tail's, not to whichever of the two a widened array would take:
        // `int|string` fits `bar` as well as `foo`.
        assert!(is_subtype(
            "array{foo: int, bar: string}",
            "array{foo: int, ...<string, string>}"
        ));
        assert!(!is_subtype(
            "array{foo: int, bar: int}",
            "array{foo: int, ...<string, string>}"
        ));
        assert!(!is_subtype(
            "array{foo: string, bar: string}",
            "array{foo: int, ...<string, string>}"
        ));
    }

    /// A tail may hold more entries than the shape lists, which a sealed
    /// shape does not allow, and what it holds has to fit the other tail.
    #[test]
    fn an_unsealed_shape_is_a_subtype_only_of_an_unsealed_shape_its_tail_fits() {
        let is_subtype =
            |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

        assert!(!is_subtype("array{foo: int, ...}", "array{foo: int}"));
        assert!(is_subtype(
            "array{foo: int, bar: string, ...}",
            "array{foo: int, ...}"
        ));
        assert!(!is_subtype(
            "array{foo: string, ...}",
            "array{foo: int, ...}"
        ));
        assert!(is_subtype(
            "array{foo: int, ...<string, int>}",
            "array{foo: int, ...<array-key, int>}"
        ));
        assert!(!is_subtype(
            "array{foo: int, ...<string, int>}",
            "array{foo: int, ...<string, string>}"
        ));
        assert!(!is_subtype(
            "array{foo: int, ...<array-key, int>}",
            "array{foo: int, ...<string, int>}"
        ));
        // The tail may hold `bar` itself, which the other side allows only
        // as an `int`.
        assert!(!is_subtype(
            "array{foo: int, ...<string, string>}",
            "array{foo: int, bar?: int, ...<string, string>}"
        ));
        assert!(is_subtype(
            "array{foo: int, ...<string, int>}",
            "array{foo: int, bar?: int, ...<string, int>}"
        ));
    }

    /// An unsealed `list{…, ...}` keeps the list promise, so only a list
    /// satisfies it, and its tail continues the count with `int` keys.
    #[test]
    fn an_unsealed_list_is_satisfied_only_by_a_list() {
        let is_subtype =
            |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

        assert!(is_subtype("list{string, int}", "list{string, ...<int>}"));
        assert!(is_subtype("array{string, int}", "list{string, ...<int>}"));
        assert!(!is_subtype(
            "list{string, string}",
            "list{string, ...<int>}"
        ));
        assert!(!is_subtype("array{a: string}", "list{string, ...}"));
        assert!(!is_subtype("array{1: string, 0: int}", "list{string, ...}"));
        assert!(is_subtype(
            "list{string, ...<int>}",
            "list{string|int, ...<int|string>}"
        ));
        // Its tail may hold any `int` key, which is not the next index.
        assert!(!is_subtype(
            "array{0: string, ...<int, int>}",
            "list{string, ...<int>}"
        ));
    }

    /// An array that is not itself a shape lists no entries, so it lacks
    /// every one an unsealed shape requires, though it fits the generic
    /// array the shape widens to.
    #[test]
    fn a_plain_array_is_an_unsealed_shape_with_no_entries_of_its_own() {
        let is_subtype =
            |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

        assert!(!is_subtype("array<string, int>", "array{foo: int, ...}"));
        assert!(!is_subtype(
            "non-empty-array<string, int>",
            "array{foo: int, ...}"
        ));
        assert!(!is_subtype("list<int>", "list{int, ...}"));
        assert!(!is_subtype("non-empty-list<int>", "list{int, ...}"));
        assert!(!is_subtype("int[]", "array{foo: int, ...}"));
        assert!(!is_subtype("array", "array{foo: int, ...}"));
        // An optional entry may turn up in the array, holding what it holds.
        assert!(is_subtype("array<string, int>", "array{foo?: int, ...}"));
        assert!(!is_subtype(
            "array<string, string>",
            "array{foo?: int, ...}"
        ));
        assert!(is_subtype("list<int>", "list{0?: int, ...<int>}"));
        assert!(!is_subtype("array<int, int>", "list{0?: int, ...<int>}"));
        // And whatever else it holds has to fit the tail.
        assert!(!is_subtype(
            "array<string, string>",
            "array{foo?: string, ...<string, int>}"
        ));
    }

    #[test]
    fn array_is_subtype_of_iterable() {
        assert!(PhpType::array().is_subtype_of(&PhpType::iterable()));
    }

    #[test]
    fn closure_is_subtype_of_callable() {
        assert!(PhpType::named(atom("Closure")).is_subtype_of(&PhpType::callable()));
    }

    #[test]
    fn fqn_closure_is_subtype_of_callable() {
        assert!(PhpType::named(atom("\\Closure")).is_subtype_of(&PhpType::callable()));
    }

    #[test]
    fn fqn_closure_is_subtype_of_callable_union_null() {
        let callable_or_null = PhpType::union(vec![PhpType::callable(), PhpType::null()]);
        assert!(PhpType::named(atom("\\Closure")).is_subtype_of(&callable_or_null));
    }

    // ── Scalar / numeric / array-key supertypes ─────────────────────

    #[test]
    fn int_is_subtype_of_scalar() {
        assert!(PhpType::int().is_subtype_of(&PhpType::named(atom("scalar"))));
    }

    #[test]
    fn string_is_subtype_of_array_key() {
        assert!(PhpType::string().is_subtype_of(&PhpType::named(atom("array-key"))));
    }

    #[test]
    fn array_key_is_subtype_of_int_string_union() {
        let int_or_string = PhpType::union(vec![PhpType::int(), PhpType::string()]);
        assert!(PhpType::named(atom("array-key")).is_subtype_of(&int_or_string));
    }

    #[test]
    fn int_string_union_is_subtype_of_array_key() {
        let int_or_string = PhpType::union(vec![PhpType::int(), PhpType::string()]);
        assert!(int_or_string.is_subtype_of(&PhpType::named(atom("array-key"))));
    }

    #[test]
    fn array_key_is_subtype_of_scalar() {
        assert!(PhpType::named(atom("array-key")).is_subtype_of(&PhpType::named(atom("scalar"))));
    }

    #[test]
    fn array_key_is_not_subtype_of_int_alone() {
        assert!(!PhpType::named(atom("array-key")).is_subtype_of(&PhpType::int()));
    }

    #[test]
    fn int_is_subtype_of_numeric() {
        assert!(PhpType::int().is_subtype_of(&PhpType::numeric()));
    }

    // ── Nullable / union subtyping ──────────────────────────────────

    #[test]
    fn null_is_subtype_of_nullable() {
        assert!(PhpType::null().is_subtype_of(&PhpType::parse("?string")));
    }

    #[test]
    fn string_is_subtype_of_nullable_string() {
        assert!(PhpType::string().is_subtype_of(&PhpType::parse("?string")));
    }

    #[test]
    fn nullable_is_not_subtype_of_non_nullable() {
        assert!(!PhpType::parse("?string").is_subtype_of(&PhpType::string()));
    }

    #[test]
    fn union_member_is_subtype_of_union() {
        assert!(PhpType::int().is_subtype_of(&PhpType::parse("int|string")));
    }

    #[test]
    fn union_is_subtype_when_all_members_are() {
        assert!(PhpType::parse("int|float").is_subtype_of(&PhpType::float()));
    }

    #[test]
    fn union_is_not_subtype_when_member_is_not() {
        assert!(!PhpType::parse("int|string").is_subtype_of(&PhpType::int()));
    }

    // ── Intersection subtyping ──────────────────────────────────────

    #[test]
    fn intersection_is_subtype_when_any_member_is() {
        // Foo & Bar <: Foo
        let inter = PhpType::intersection(vec![
            PhpType::named(atom("Foo")),
            PhpType::named(atom("Bar")),
        ]);
        assert!(inter.is_subtype_of(&PhpType::named(atom("Foo"))));
    }

    #[test]
    fn subtype_of_intersection_requires_all() {
        // Foo <: Foo & Bar — false (Foo is not necessarily a Bar)
        let inter = PhpType::intersection(vec![
            PhpType::named(atom("Foo")),
            PhpType::named(atom("Bar")),
        ]);
        assert!(!PhpType::named(atom("Foo")).is_subtype_of(&inter));
    }

    // ── Array / generic subtyping ───────────────────────────────────

    #[test]
    fn array_slice_is_subtype_of_array() {
        assert!(PhpType::parse("string[]").is_subtype_of(&PhpType::array()));
    }

    #[test]
    fn array_slice_is_not_subtype_of_object() {
        assert!(!PhpType::parse("string[]").is_subtype_of(&PhpType::object()));
    }

    #[test]
    fn array_shape_is_subtype_of_array() {
        assert!(PhpType::parse("array{name: string}").is_subtype_of(&PhpType::array()));
    }

    #[test]
    fn array_shape_is_subtype_of_generic_array_string_mixed() {
        assert!(
            PhpType::parse("array{id: int, refunded_amount: string}")
                .is_subtype_of(&PhpType::parse("array<string, mixed>"))
        );
    }

    #[test]
    fn array_shape_is_subtype_of_generic_array_string_scalar() {
        assert!(
            PhpType::parse("array{name: string, age: int}")
                .is_subtype_of(&PhpType::parse("array<string, string|int>"))
        );
    }

    #[test]
    fn array_shape_not_subtype_of_generic_array_wrong_value() {
        // Shape has an int value but supertype requires string values.
        assert!(
            !PhpType::parse("array{name: string, age: int}")
                .is_subtype_of(&PhpType::parse("array<string, string>"))
        );
    }

    #[test]
    fn array_shape_is_subtype_of_generic_array_single_param() {
        // array<mixed> — only value type checked.
        assert!(
            PhpType::parse("array{name: string, count: int}")
                .is_subtype_of(&PhpType::parse("array<mixed>"))
        );
    }

    #[test]
    fn array_shape_is_subtype_of_array_slice() {
        // array{name: string, label: string} <: string[]
        assert!(
            PhpType::parse("array{name: string, label: string}")
                .is_subtype_of(&PhpType::parse("string[]"))
        );
    }

    #[test]
    fn array_shape_not_subtype_of_array_slice_wrong_value() {
        assert!(
            !PhpType::parse("array{name: string, age: int}")
                .is_subtype_of(&PhpType::parse("string[]"))
        );
    }

    #[test]
    fn array_shape_with_int_keys_subtype_of_array_int_mixed() {
        // Positional entries have int keys.
        assert!(
            PhpType::parse("array{string, int}")
                .is_subtype_of(&PhpType::parse("array<int, mixed>"))
        );
    }

    #[test]
    fn generic_array_is_subtype_of_array() {
        assert!(PhpType::parse("array<int, string>").is_subtype_of(&PhpType::array()));
    }

    #[test]
    fn generic_array_covariance() {
        assert!(
            PhpType::parse("array<int, string>")
                .is_subtype_of(&PhpType::parse("array<int, string>"))
        );
    }

    #[test]
    fn generic_list_is_subtype_of_generic_array() {
        assert!(PhpType::parse("list<string>").is_subtype_of(&PhpType::parse("array<string>")));
    }

    #[test]
    fn array_like_generics_compare_across_arities() {
        // `list<V>` is `array<int, V>` spelled at a different arity, so the
        // key/value pair has to be compared rather than the argument lists.
        assert!(
            PhpType::parse("list<string>").is_subtype_of(&PhpType::parse("array<int, string>"))
        );
        assert!(
            PhpType::parse("list<array{item: string, qty: int}>")
                .is_subtype_of(&PhpType::parse("array<int, array<string, mixed>>"))
        );
        // `array<V>` keys on `array-key`, which a `string` key cannot accept.
        assert!(PhpType::parse("array<string, int>").is_subtype_of(&PhpType::parse("array<int>")));
        assert!(!PhpType::parse("array<int>").is_subtype_of(&PhpType::parse("array<string, int>")));
        // A one-argument `iterable` says nothing about its key type.
        assert!(
            PhpType::parse("array<int, string>").is_subtype_of(&PhpType::parse("iterable<string>"))
        );
    }

    #[test]
    fn generic_array_is_not_subtype_of_list_across_arities() {
        // A `list` supertype demands sequential integer keys.
        assert!(
            !PhpType::parse("array<int, string>").is_subtype_of(&PhpType::parse("list<string>"))
        );
    }

    #[test]
    fn array_slice_covariance() {
        // int[] <: int[] — reflexive
        assert!(PhpType::parse("int[]").is_subtype_of(&PhpType::parse("int[]")));
    }

    #[test]
    fn array_slice_is_not_subtype_of_a_non_empty_or_list_array() {
        // `T[]` can be empty and can skip keys, the way `array<T>` can.
        for supertype in [
            "non-empty-array<mixed>",
            "non-empty-array<int, int>",
            "list<int>",
            "non-empty-list<int>",
        ] {
            assert!(
                !PhpType::parse("int[]").is_subtype_of(&PhpType::parse(supertype)),
                "int[] is not a {supertype}"
            );
        }
        assert!(PhpType::parse("int[]").is_subtype_of(&PhpType::parse("array<mixed>")));
        assert!(PhpType::parse("int[]").is_subtype_of(&PhpType::parse("iterable<int>")));
    }

    // ── class-string subtyping ──────────────────────────────────────

    #[test]
    fn class_string_generic_is_subtype_of_bare_class_string() {
        assert!(
            PhpType::parse("class-string<User>").is_subtype_of(&PhpType::parse("class-string"))
        );
    }

    #[test]
    fn class_string_generic_is_subtype_of_string() {
        assert!(PhpType::parse("class-string<User>").is_subtype_of(&PhpType::string()));
    }

    // ── Callable subtyping ──────────────────────────────────────────

    /// An `iterable` may be a `Traversable`, which no array type holds.
    #[test]
    fn iterable_is_no_array() {
        let fits = |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));
        assert!(!fits("iterable<int>", "array<int>"));
        assert!(!fits("iterable<int>", "array"));
        assert!(fits("iterable<int>", "iterable"));
        assert!(fits("iterable<int>", "iterable<mixed>"));
        assert!(fits("array<int>", "iterable<int>"));
    }

    #[test]
    fn callable_is_subtype_of_named_callable() {
        assert!(PhpType::parse("callable(int): string").is_subtype_of(&PhpType::callable()));
    }

    #[test]
    fn callable_covariant_return() {
        // callable(): int <: callable(): float (int <: float)
        assert!(
            PhpType::parse("callable(): int").is_subtype_of(&PhpType::parse("callable(): float"))
        );
    }

    /// A callable that takes fewer parameters ignores the extra arguments,
    /// one that requires more is called without them, and a variadic one
    /// takes them all.
    #[test]
    fn callable_parameter_counts() {
        let fits = |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));
        assert!(fits("callable(): void", "callable(int): void"));
        assert!(fits("callable(int, int=): void", "callable(int): void"));
        assert!(fits(
            "callable(int ...$xs): void",
            "callable(int, int): void"
        ));
        assert!(!fits("callable(int, int): void", "callable(int): void"));
        assert!(!fits(
            "callable(string ...$xs): void",
            "callable(int, int): void"
        ));
    }

    // ── Literal subtyping ───────────────────────────────────────────

    #[test]
    fn literal_int_is_subtype_of_int() {
        assert!(PhpType::literal_int("42").is_subtype_of(&PhpType::int()));
    }

    #[test]
    fn literal_string_is_subtype_of_string() {
        assert!(PhpType::literal_string_raw("'hello'").is_subtype_of(&PhpType::string()));
    }

    #[test]
    fn literal_int_is_subtype_of_float() {
        assert!(PhpType::literal_int("42").is_subtype_of(&PhpType::float()));
    }

    #[test]
    fn literal_numeric_string_is_subtype_of_numeric_string() {
        assert!(
            PhpType::literal_string_raw("'0.00'").is_subtype_of(&PhpType::parse("numeric-string"))
        );
    }

    #[test]
    fn literal_integer_string_is_subtype_of_numeric_string() {
        assert!(
            PhpType::literal_string_raw("'42'").is_subtype_of(&PhpType::parse("numeric-string"))
        );
    }

    #[test]
    fn literal_non_numeric_string_is_not_subtype_of_numeric_string() {
        assert!(
            !PhpType::literal_string_raw("'hello'")
                .is_subtype_of(&PhpType::parse("numeric-string"))
        );
    }

    #[test]
    fn literal_empty_string_is_not_subtype_of_non_empty_string() {
        assert!(
            !PhpType::literal_string_raw("''").is_subtype_of(&PhpType::parse("non-empty-string"))
        );
    }

    #[test]
    fn literal_non_empty_string_is_subtype_of_non_empty_string() {
        assert!(
            PhpType::literal_string_raw("'foo'").is_subtype_of(&PhpType::parse("non-empty-string"))
        );
    }

    #[test]
    fn literal_string_is_subtype_of_truthy_string() {
        assert!(
            PhpType::literal_string_raw("'foo'").is_subtype_of(&PhpType::parse("truthy-string"))
        );
    }

    #[test]
    fn literal_zero_string_is_not_subtype_of_truthy_string() {
        assert!(
            !PhpType::literal_string_raw("'0'").is_subtype_of(&PhpType::parse("truthy-string"))
        );
    }

    #[test]
    fn literal_empty_string_is_not_subtype_of_truthy_string() {
        assert!(!PhpType::literal_string_raw("''").is_subtype_of(&PhpType::parse("truthy-string")));
    }

    #[test]
    fn literal_negative_numeric_string_is_subtype_of_numeric_string() {
        assert!(
            PhpType::literal_string_raw("'-3.14'").is_subtype_of(&PhpType::parse("numeric-string"))
        );
    }

    #[test]
    fn literal_source_syntax_string_is_not_subtype_of_numeric_string() {
        // A runtime string is numeric per PHP's is_numeric, which does
        // not accept underscores or hex/binary/octal prefixes even
        // though they are valid in PHP source literals.
        for raw in ["'1_000'", "'0xFF'", "'0b101'", "'0o17'"] {
            assert!(
                !PhpType::literal_string_raw(raw).is_subtype_of(&PhpType::parse("numeric-string")),
                "{raw} should not be a numeric-string"
            );
        }
    }

    #[test]
    fn literal_numeric_string_follows_php_8_grammar() {
        for raw in [
            "' 42 '",
            "'+.5'",
            "'5.'",
            "'-1.5e+2'",
            "'1e309'",
            "'\t7\r\n'",
        ] {
            assert!(
                PhpType::literal_string_raw(raw).is_subtype_of(&PhpType::parse("numeric-string")),
                "{raw} should be a PHP numeric-string"
            );
        }

        for raw in ["'INF'", "'-inf'", "'NaN'", "'.'", "'1e'", "'+'"] {
            assert!(
                !PhpType::literal_string_raw(raw).is_subtype_of(&PhpType::parse("numeric-string")),
                "{raw} should not be a PHP numeric-string"
            );
        }
    }

    // ── IntRange subtyping ──────────────────────────────────────────

    #[test]
    fn int_range_is_subtype_of_int() {
        assert!(PhpType::int_range("0", "100").is_subtype_of(&PhpType::int()));
    }

    #[test]
    fn integer_literal_is_subtype_of_int_range() {
        assert!(PhpType::literal_int("10000").is_subtype_of(&PhpType::int_range("0", "max")));
        assert!(PhpType::literal_int("1").is_subtype_of(&PhpType::int_range("1", "59")));
        assert!(!PhpType::literal_int("0").is_subtype_of(&PhpType::int_range("1", "59")));
    }

    #[test]
    fn float_literal_is_not_subtype_of_int_range() {
        assert!(!PhpType::literal_float("1.0").is_subtype_of(&PhpType::int_range("0", "max")));
    }

    // ── Integer literal <: named refined-int ─────────────────────

    #[test]
    fn positive_integer_literal_is_subtype_of_non_negative_int() {
        assert!(PhpType::literal_int("1").is_subtype_of(&PhpType::named(atom("non-negative-int"))));
    }

    #[test]
    fn positive_integer_literal_is_subtype_of_positive_int() {
        assert!(PhpType::literal_int("1").is_subtype_of(&PhpType::named(atom("positive-int"))));
    }

    #[test]
    fn zero_literal_is_not_subtype_of_positive_int() {
        assert!(!PhpType::literal_int("0").is_subtype_of(&PhpType::named(atom("positive-int"))));
    }

    #[test]
    fn zero_literal_is_subtype_of_non_negative_int() {
        assert!(PhpType::literal_int("0").is_subtype_of(&PhpType::named(atom("non-negative-int"))));
    }

    #[test]
    fn zero_literal_is_not_subtype_of_non_zero_int() {
        assert!(!PhpType::literal_int("0").is_subtype_of(&PhpType::named(atom("non-zero-int"))));
    }

    #[test]
    fn positive_integer_literal_is_subtype_of_non_zero_int() {
        assert!(PhpType::literal_int("1").is_subtype_of(&PhpType::named(atom("non-zero-int"))));
    }

    #[test]
    fn negative_integer_literal_is_subtype_of_negative_int() {
        assert!(PhpType::literal_int("-1").is_subtype_of(&PhpType::named(atom("negative-int"))));
    }

    #[test]
    fn positive_integer_literal_is_not_subtype_of_negative_int() {
        assert!(!PhpType::literal_int("1").is_subtype_of(&PhpType::named(atom("negative-int"))));
    }

    #[test]
    fn zero_literal_is_subtype_of_non_positive_int() {
        assert!(PhpType::literal_int("0").is_subtype_of(&PhpType::named(atom("non-positive-int"))));
    }

    // ── IntRange <: refined-int ──────────────────────────────────

    #[test]
    fn int_range_0_max_is_subtype_of_non_negative_int() {
        assert!(
            PhpType::int_range("0", "max").is_subtype_of(&PhpType::named(atom("non-negative-int")))
        );
    }

    #[test]
    fn int_range_1_max_is_subtype_of_positive_int() {
        assert!(
            PhpType::int_range("1", "max").is_subtype_of(&PhpType::named(atom("positive-int")))
        );
    }

    #[test]
    fn int_range_1_max_is_subtype_of_non_negative_int() {
        // positive-int range is a subset of non-negative-int range
        assert!(
            PhpType::int_range("1", "max").is_subtype_of(&PhpType::named(atom("non-negative-int")))
        );
    }

    #[test]
    fn int_range_min_neg1_is_subtype_of_negative_int() {
        assert!(
            PhpType::int_range("min", "-1").is_subtype_of(&PhpType::named(atom("negative-int")))
        );
    }

    #[test]
    fn int_range_min_0_is_subtype_of_non_positive_int() {
        assert!(
            PhpType::int_range("min", "0").is_subtype_of(&PhpType::named(atom("non-positive-int")))
        );
    }

    #[test]
    fn int_range_0_100_is_subtype_of_non_negative_int() {
        assert!(
            PhpType::int_range("0", "100").is_subtype_of(&PhpType::named(atom("non-negative-int")))
        );
    }

    #[test]
    fn int_range_neg1_max_is_not_subtype_of_non_negative_int() {
        assert!(
            !PhpType::int_range("-1", "max")
                .is_subtype_of(&PhpType::named(atom("non-negative-int")))
        );
    }

    #[test]
    fn int_range_0_max_is_not_subtype_of_positive_int() {
        // 0..max includes 0 which is not positive
        assert!(
            !PhpType::int_range("0", "max").is_subtype_of(&PhpType::named(atom("positive-int")))
        );
    }

    // ── refined-int <: IntRange ─────────────────────────────────────

    #[test]
    fn non_negative_int_is_subtype_of_int_range_0_max() {
        assert!(
            PhpType::named(atom("non-negative-int")).is_subtype_of(&PhpType::int_range("0", "max"))
        );
    }

    #[test]
    fn positive_int_is_subtype_of_int_range_0_max() {
        assert!(
            PhpType::named(atom("positive-int")).is_subtype_of(&PhpType::int_range("0", "max"))
        );
    }

    #[test]
    fn negative_int_is_subtype_of_int_range_min_neg1() {
        assert!(
            PhpType::named(atom("negative-int")).is_subtype_of(&PhpType::int_range("min", "-1"))
        );
    }

    #[test]
    fn positive_int_is_not_subtype_of_int_range_min_neg1() {
        assert!(
            !PhpType::named(atom("positive-int")).is_subtype_of(&PhpType::int_range("min", "-1"))
        );
    }

    // ── IntRange <: IntRange ────────────────────────────────────────

    #[test]
    fn int_range_1_50_is_subtype_of_0_100() {
        assert!(PhpType::int_range("1", "50").is_subtype_of(&PhpType::int_range("0", "100")));
    }

    #[test]
    fn int_range_0_100_is_not_subtype_of_1_50() {
        assert!(!PhpType::int_range("0", "100").is_subtype_of(&PhpType::int_range("1", "50")));
    }

    #[test]
    fn int_range_0_max_is_subtype_of_0_max() {
        assert!(PhpType::int_range("0", "max").is_subtype_of(&PhpType::int_range("0", "max")));
    }

    // ── refined-int <: refined-int ──────────────────────────────────

    #[test]
    fn positive_int_is_subtype_of_non_negative_int() {
        assert!(
            PhpType::named(atom("positive-int"))
                .is_subtype_of(&PhpType::named(atom("non-negative-int")))
        );
    }

    #[test]
    fn negative_int_is_subtype_of_non_positive_int() {
        assert!(
            PhpType::named(atom("negative-int"))
                .is_subtype_of(&PhpType::named(atom("non-positive-int")))
        );
    }

    #[test]
    fn non_negative_int_is_not_subtype_of_positive_int() {
        // non-negative includes 0, positive doesn't
        assert!(
            !PhpType::named(atom("non-negative-int"))
                .is_subtype_of(&PhpType::named(atom("positive-int")))
        );
    }

    #[test]
    fn positive_int_is_not_subtype_of_negative_int() {
        assert!(
            !PhpType::named(atom("positive-int"))
                .is_subtype_of(&PhpType::named(atom("negative-int")))
        );
    }

    // ── non-zero-int subtyping ──────────────────────────────────────

    #[test]
    fn positive_int_is_subtype_of_non_zero_int() {
        assert!(
            PhpType::named(atom("positive-int"))
                .is_subtype_of(&PhpType::named(atom("non-zero-int")))
        );
    }

    #[test]
    fn negative_int_is_subtype_of_non_zero_int() {
        assert!(
            PhpType::named(atom("negative-int"))
                .is_subtype_of(&PhpType::named(atom("non-zero-int")))
        );
    }

    #[test]
    fn non_negative_int_is_not_subtype_of_non_zero_int() {
        // non-negative includes 0
        assert!(
            !PhpType::named(atom("non-negative-int"))
                .is_subtype_of(&PhpType::named(atom("non-zero-int")))
        );
    }

    #[test]
    fn non_positive_int_is_not_subtype_of_non_zero_int() {
        // non-positive includes 0
        assert!(
            !PhpType::named(atom("non-positive-int"))
                .is_subtype_of(&PhpType::named(atom("non-zero-int")))
        );
    }

    #[test]
    fn int_range_1_max_is_subtype_of_non_zero_int() {
        assert!(
            PhpType::int_range("1", "max").is_subtype_of(&PhpType::named(atom("non-zero-int")))
        );
    }

    #[test]
    fn int_range_min_neg1_is_subtype_of_non_zero_int() {
        assert!(
            PhpType::int_range("min", "-1").is_subtype_of(&PhpType::named(atom("non-zero-int")))
        );
    }

    #[test]
    fn int_range_0_max_is_not_subtype_of_non_zero_int() {
        // includes 0
        assert!(
            !PhpType::int_range("0", "max").is_subtype_of(&PhpType::named(atom("non-zero-int")))
        );
    }

    #[test]
    fn int_range_neg5_5_is_not_subtype_of_non_zero_int() {
        // includes 0
        assert!(
            !PhpType::int_range("-5", "5").is_subtype_of(&PhpType::named(atom("non-zero-int")))
        );
    }

    #[test]
    fn php_integer_literal_syntaxes_compare_by_value() {
        assert!(PhpType::literal_int("0x10").is_subtype_of(&PhpType::literal_int("16")));
        assert!(PhpType::literal_int("0b1010").is_subtype_of(&PhpType::literal_int("10")));
        assert!(PhpType::literal_int("0o10").is_subtype_of(&PhpType::literal_int("8")));
        assert!(PhpType::literal_int("1_000").is_subtype_of(&PhpType::literal_int("1000")));
    }

    #[test]
    fn php_float_literal_syntaxes_compare_by_value() {
        assert!(PhpType::literal_float("1.0").is_subtype_of(&PhpType::literal_float("1.00")));
        assert!(PhpType::literal_float("1e3").is_subtype_of(&PhpType::literal_float("1000.0")));
        assert!(PhpType::literal_float("1_2.5e2").is_subtype_of(&PhpType::literal_float("1250.0")));
    }

    // ── Unrelated types ─────────────────────────────────────────────

    #[test]
    fn string_is_not_subtype_of_int() {
        assert!(!PhpType::string().is_subtype_of(&PhpType::int()));
    }

    #[test]
    fn unrelated_classes_are_not_subtypes() {
        assert!(!PhpType::named(atom("Cat")).is_subtype_of(&PhpType::named(atom("Dog"))));
    }

    // ── Aliases ─────────────────────────────────────────────────────

    #[test]
    fn integer_alias_subtype_of_int() {
        assert!(PhpType::named(atom("integer")).is_subtype_of(&PhpType::int()));
    }

    #[test]
    fn boolean_alias_subtype_of_bool() {
        assert!(PhpType::named(atom("boolean")).is_subtype_of(&PhpType::bool()));
    }

    // ── object shape <: object ──────────────────────────────────────

    #[test]
    fn object_shape_is_subtype_of_object() {
        assert!(PhpType::parse("object{name: string}").is_subtype_of(&PhpType::object()));
    }
}

// ── Simplification tests ────────────────────────────────────────────

mod simplification_tests {
    use super::*;

    #[test]
    fn dedup_union() {
        let t = PhpType::union(vec![PhpType::string(), PhpType::string()]);
        assert_eq!(t.simplified().to_string(), "string");
    }

    #[test]
    fn true_false_becomes_bool() {
        let t = PhpType::union(vec![PhpType::true_(), PhpType::false_()]);
        assert_eq!(t.simplified().to_string(), "bool");
    }

    #[test]
    fn true_false_with_extra_member() {
        let t = PhpType::union(vec![PhpType::true_(), PhpType::false_(), PhpType::null()]);
        let s = t.simplified();
        let display = s.to_string();
        assert!(display.contains("bool"), "should contain bool: {display}");
        assert!(display.contains("null"), "should contain null: {display}");
        assert!(
            !display.contains("true"),
            "should not contain true: {display}"
        );
        assert!(
            !display.contains("false"),
            "should not contain false: {display}"
        );
    }

    #[test]
    fn mixed_absorbs_union() {
        let t = PhpType::union(vec![PhpType::mixed(), PhpType::string(), PhpType::int()]);
        assert_eq!(t.simplified().to_string(), "mixed");
    }

    #[test]
    fn scalar_refinement_absorbed() {
        let t = PhpType::union(vec![PhpType::named(atom("positive-int")), PhpType::int()]);
        assert_eq!(t.simplified().to_string(), "int");
    }

    #[test]
    fn non_empty_string_absorbed_by_string() {
        let t = PhpType::union(vec![
            PhpType::named(atom("non-empty-string")),
            PhpType::string(),
        ]);
        assert_eq!(t.simplified().to_string(), "string");
    }

    #[test]
    fn list_absorbed_by_array() {
        let t = PhpType::union(vec![PhpType::named(atom("list")), PhpType::array()]);
        assert_eq!(t.simplified().to_string(), "array");
    }

    #[test]
    fn single_member_union_unwrapped() {
        let t = PhpType::union(vec![PhpType::int()]);
        assert_eq!(t.simplified(), PhpType::int());
    }

    #[test]
    fn single_member_intersection_unwrapped() {
        let t = PhpType::intersection(vec![PhpType::named(atom("Foo"))]);
        assert_eq!(t.simplified(), PhpType::named(atom("Foo")));
    }

    #[test]
    fn nullable_never_becomes_null() {
        let t = PhpType::nullable(PhpType::never());
        assert_eq!(t.simplified(), PhpType::null());
    }

    #[test]
    fn nullable_null_becomes_null() {
        let t = PhpType::nullable(PhpType::null());
        assert_eq!(t.simplified(), PhpType::null());
    }

    #[test]
    fn nullable_mixed_becomes_mixed() {
        let t = PhpType::nullable(PhpType::mixed());
        assert_eq!(t.simplified(), PhpType::mixed());
    }

    #[test]
    fn nested_union_flattened() {
        let t = PhpType::union(vec![
            PhpType::union(vec![
                PhpType::named(atom("Foo")),
                PhpType::named(atom("Bar")),
            ]),
            PhpType::named(atom("Baz")),
        ]);
        let s = t.simplified();
        if let TypeKind::Union(members) = &s.kind() {
            assert_eq!(members.len(), 3);
        } else {
            panic!("Expected Union, got {s:?}");
        }
    }

    #[test]
    fn nested_intersection_flattened() {
        let t = PhpType::intersection(vec![
            PhpType::intersection(vec![
                PhpType::named(atom("Foo")),
                PhpType::named(atom("Bar")),
            ]),
            PhpType::named(atom("Baz")),
        ]);
        let s = t.simplified();
        if let TypeKind::Intersection(members) = &s.kind() {
            assert_eq!(members.len(), 3);
        } else {
            panic!("Expected Intersection, got {s:?}");
        }
    }

    #[test]
    fn intersection_with_never_collapses() {
        let t = PhpType::intersection(vec![PhpType::named(atom("Foo")), PhpType::never()]);
        assert_eq!(t.simplified(), PhpType::never());
    }

    #[test]
    fn generic_args_simplified() {
        let t = PhpType::generic(
            "array",
            vec![PhpType::union(vec![PhpType::true_(), PhpType::false_()])],
        );
        let s = t.simplified();
        assert_eq!(s.to_string(), "array<bool>");
    }

    #[test]
    fn dedup_case_insensitive() {
        let t = PhpType::union(vec![PhpType::named(atom("String")), PhpType::string()]);
        // Should deduplicate — only one remains.
        let s = t.simplified();
        assert!(
            !matches!(s.kind(), TypeKind::Union(_)),
            "should be unwrapped: {s:?}"
        );
    }

    #[test]
    fn dedup_preserves_case_sensitive_payloads_and_number_class_names() {
        let literal_union = PhpType::union(vec![
            PhpType::literal_string_raw("'A'"),
            PhpType::literal_string_raw("'a'"),
        ]);
        assert_eq!(literal_union.simplified().to_string(), "'A'|'a'");

        let upper = PhpType::generic("Box", vec![PhpType::literal_string_raw("'A'")]);
        let lower = PhpType::generic("box", vec![PhpType::literal_string_raw("'a'")]);
        let generic_union = PhpType::union(vec![upper.clone(), lower.clone()]);
        assert_eq!(
            generic_union.simplified(),
            PhpType::union(vec![upper, lower])
        );

        let number_class = PhpType::union(vec![
            PhpType::named(atom("number")),
            PhpType::named(atom("Number")),
        ]);
        assert_eq!(number_class.simplified(), number_class);

        let static_class_bounds = PhpType::union(vec![
            PhpType::static_type(atom("number")),
            PhpType::static_type(atom("Number")),
        ]);
        assert_eq!(
            static_class_bounds.simplified(),
            PhpType::static_type(atom("number"))
        );

        let generic_class_names = PhpType::union(vec![
            PhpType::generic("number", vec![PhpType::int()]),
            PhpType::generic("Number", vec![PhpType::int()]),
        ]);
        assert_eq!(
            generic_class_names.simplified(),
            PhpType::generic("number", vec![PhpType::int()])
        );
    }

    #[test]
    fn simplification_keeps_one_representative_for_mutual_scalar_aliases() {
        assert_eq!(
            PhpType::union(vec![PhpType::int(), PhpType::named(atom("integer"))]).simplified(),
            PhpType::int()
        );
        assert_eq!(
            PhpType::union(vec![PhpType::float(), PhpType::named(atom("double"))]).simplified(),
            PhpType::float()
        );
    }

    #[test]
    fn dedup_recognizes_equivalent_literal_spellings() {
        assert_eq!(
            PhpType::union(vec![PhpType::literal_int("1"), PhpType::literal_int("0x1"),])
                .simplified(),
            PhpType::literal_int("1")
        );
        assert_eq!(
            PhpType::union(vec![
                PhpType::literal_float("1.0"),
                PhpType::literal_float("1e0"),
            ])
            .simplified(),
            PhpType::literal_float("1.0")
        );
        assert_eq!(
            PhpType::union(vec![
                PhpType::literal_string_raw("'x'"),
                PhpType::literal_string_raw("\"x\""),
            ])
            .simplified(),
            PhpType::literal_string_raw("'x'")
        );
    }

    #[test]
    fn dedup_does_not_equate_escaped_single_and_double_quoted_strings() {
        let escaped = PhpType::union(vec![
            PhpType::literal_string_raw(r"'\n'"),
            PhpType::literal_string_raw(r#""\n""#),
        ])
        .simplified();

        assert_eq!(escaped.union_members().len(), 2);
    }

    #[test]
    fn broad_scalar_absorbs_only_its_matching_literal_kind() {
        assert_eq!(
            PhpType::union(vec![
                PhpType::string(),
                PhpType::literal_string_raw("'foo'")
            ])
            .simplified(),
            PhpType::string()
        );
        assert_eq!(
            PhpType::union(vec![PhpType::int(), PhpType::literal_int("1")]).simplified(),
            PhpType::int()
        );
        assert_eq!(
            PhpType::union(vec![PhpType::float(), PhpType::literal_float("1.5")]).simplified(),
            PhpType::float()
        );
        assert_eq!(
            PhpType::union(vec![PhpType::float(), PhpType::literal_int("1")])
                .simplified()
                .to_string(),
            "float|1"
        );
    }

    #[test]
    fn runtime_value_join_separates_value_sets_from_parameter_coercion() {
        assert_eq!(
            PhpType::join_runtime_value_types(vec![PhpType::int(), PhpType::float()]).to_string(),
            "int|float"
        );
        assert_eq!(
            PhpType::join_runtime_value_types(vec![PhpType::float(), PhpType::literal_int("1"),])
                .to_string(),
            "float|1"
        );
        assert_eq!(
            PhpType::join_runtime_value_types(vec![
                PhpType::literal_int("1"),
                PhpType::int(),
                PhpType::float(),
            ])
            .to_string(),
            "int|float"
        );
        assert_eq!(
            PhpType::join_runtime_value_types(vec![
                PhpType::int(),
                PhpType::named(atom("integer")),
            ]),
            PhpType::int()
        );
    }

    #[test]
    fn runtime_value_join_absorbs_literals_into_refined_string_intersection() {
        let joined = PhpType::join_runtime_value_types(vec![
            PhpType::parse("'1'|'17'"),
            PhpType::parse("literal-string&non-falsy-string"),
        ]);
        assert_eq!(joined.to_string(), "literal-string&non-falsy-string");

        // `'0'` is falsy, so the intersection does not cover it.
        let kept = PhpType::join_runtime_value_types(vec![
            PhpType::parse("'0'|'1'"),
            PhpType::parse("literal-string&non-falsy-string"),
        ]);
        assert_eq!(kept.to_string(), "'0'|(literal-string&non-falsy-string)");
    }

    /// A benevolent union stays benevolent through a join that adds nothing
    /// it does not already hold, and becomes enforced again once something
    /// outside it joins.
    #[test]
    fn runtime_value_join_keeps_benevolence_it_still_covers() {
        let lenient = PhpType::benevolent(PhpType::parse("array|int|float"));
        let covered = PhpType::join_runtime_value_types(vec![
            lenient.clone(),
            PhpType::parse("array{a: true}"),
            PhpType::literal_int("0"),
        ]);
        assert!(covered.is_benevolent(), "{covered}");
        assert_eq!(covered.to_string(), "array|int|float");

        let widened = PhpType::join_runtime_value_types(vec![lenient, PhpType::string()]);
        assert!(!widened.is_benevolent(), "{widened}");
    }

    #[test]
    fn runtime_value_join_absorbs_real_value_subsets() {
        assert_eq!(
            PhpType::join_runtime_value_types(vec![PhpType::numeric(), PhpType::literal_int("1"),]),
            PhpType::numeric()
        );
        assert_eq!(
            PhpType::join_runtime_value_types(vec![
                PhpType::named(atom("scalar")),
                PhpType::literal_string_raw("'x'"),
            ]),
            PhpType::named(atom("scalar"))
        );
        assert_eq!(
            PhpType::join_runtime_value_types(vec![
                PhpType::named(atom("array-key")),
                PhpType::literal_int("1"),
            ]),
            PhpType::named(atom("array-key"))
        );
        assert_eq!(
            PhpType::join_runtime_value_types(vec![
                PhpType::parse("int<1, 10>"),
                PhpType::literal_int("5"),
            ]),
            PhpType::parse("int<1, 10>")
        );

        let number_and_class = PhpType::join_runtime_value_types(vec![
            PhpType::named(atom("number")),
            PhpType::named(atom("Number")),
        ]);
        assert_eq!(number_and_class.to_string(), "number|Number");

        assert_eq!(
            PhpType::join_runtime_value_types(vec![
                PhpType::named(atom("real")),
                PhpType::literal_float("1.5"),
            ]),
            PhpType::named(atom("real"))
        );
        assert_eq!(
            PhpType::union(vec![
                PhpType::named(atom("real")),
                PhpType::literal_float("1.5"),
            ])
            .simplified(),
            PhpType::named(atom("real"))
        );
        assert!(PhpType::literal_float("1.5").is_subtype_of(&PhpType::named(atom("real"))));
    }

    /// `real` is a float alias only in lowercase. A userland class named `Real`
    /// is a class like any other, so it must not be folded into `float`.
    #[test]
    fn capitalised_real_is_a_class_not_the_float_alias() {
        let class = PhpType::named(atom("Real"));

        assert!(!class.is_float());
        assert!(!class.is_subtype_of(&PhpType::float()));
        assert!(!PhpType::float().is_subtype_of(&class));
        assert!(!PhpType::literal_float("1.5").is_subtype_of(&class));
        assert!(!PhpType::named(atom("real")).is_subtype_of(&class));
        assert!(!class.is_subtype_of(&PhpType::named(atom("real"))));

        // Class names themselves stay case-insensitive.
        assert!(class.is_subtype_of(&PhpType::named(atom("REAL"))));

        let with_float = PhpType::union(vec![class.clone(), PhpType::literal_float("1.5")]);
        assert_eq!(with_float.simplified(), with_float);
    }

    #[test]
    fn review_regression_runtime_join_preserves_structured_coercion_domains() {
        let joined = PhpType::join_runtime_value_types(vec![
            PhpType::literal_string_raw("'tag'"),
            PhpType::parse("array<int>"),
            PhpType::parse("array<float>"),
            PhpType::parse("callable(): int"),
            PhpType::parse("callable(): float"),
        ]);

        // The two arrays join into one holding the values of both, rather
        // than one being dropped as a coercion of the other.
        let members = joined.union_members();
        assert_eq!(members.len(), 4);
        for expected in [
            PhpType::literal_string_raw("'tag'"),
            PhpType::parse("array<int|float>"),
            PhpType::parse("callable(): int"),
            PhpType::parse("callable(): float"),
        ] {
            assert!(
                members.contains(&&expected),
                "runtime join dropped structured alternative {expected}: {joined}"
            );
        }
    }

    #[test]
    fn runtime_join_keeps_shapes_up_to_the_value_limit() {
        let shapes: Vec<PhpType> = (0..256)
            .map(|i| PhpType::parse(&format!("array{{v{i}: {i}}}")))
            .collect();
        let joined = PhpType::join_runtime_value_types(shapes);
        assert_eq!(joined.union_members().len(), 256);
    }

    #[test]
    fn runtime_join_folds_shapes_past_the_value_limit_into_a_general_array() {
        let mut members = vec![PhpType::parse("Foo")];
        members.extend((0..257).map(|i| PhpType::parse(&format!("array{{v{i}: {i}}}"))));
        let joined = PhpType::join_runtime_value_types(members);
        assert_eq!(joined.to_string(), "Foo|non-empty-array<string, int>");

        // A further shape of the same kind adds nothing.
        let next = PhpType::join_runtime_value_types(vec![
            joined.clone(),
            PhpType::parse("array{v300: 300}"),
        ]);
        assert_eq!(next, joined);
    }

    #[test]
    fn runtime_join_folds_oversized_lists_into_a_list() {
        let shapes: Vec<PhpType> = (0..200)
            .map(|i| PhpType::parse(&format!("list{{'a{i}', {i}}}")))
            .collect();
        assert_eq!(
            PhpType::join_runtime_value_types(shapes).to_string(),
            "non-empty-list<string|int>"
        );
    }

    /// The shapes an entry keeps apart count against the limit along with
    /// the shapes around them: twenty shapes of two entries stay well under
    /// it, but not when one entry of each holds twelve shapes of its own.
    #[test]
    fn runtime_join_counts_the_shapes_an_entry_keeps_apart() {
        let rows = |alternatives: usize| -> Vec<String> {
            (0..alternatives)
                .map(|row| format!("array{{r{row}: int}}"))
                .collect()
        };
        let shapes = |alternatives: usize| -> Vec<PhpType> {
            let rows = rows(alternatives).join("|");
            (0..20)
                .map(|index| PhpType::parse(&format!("array{{tag: 't{index}', rows: {rows}}}")))
                .collect()
        };

        assert_eq!(
            PhpType::join_runtime_value_types(shapes(10))
                .union_members()
                .len(),
            20
        );
        // What the general array holds is joined in turn, where the twelve
        // shapes are few enough to stay apart.
        assert_eq!(
            PhpType::join_runtime_value_types(shapes(12)).to_string(),
            format!("non-empty-array<string, string|{}>", rows(12).join("|"))
        );
    }

    /// A shape alone in an entry is one value written out in source, so it
    /// counts for nothing however large it is: only the two shapes holding
    /// one each are kept apart.
    #[test]
    fn runtime_join_leaves_shapes_holding_a_large_lone_shape_apart() {
        let entries: Vec<String> = (0..300).map(|i| format!("k{i}: int")).collect();
        let large = format!("array{{{}}}", entries.join(", "));
        let joined = PhpType::join_runtime_value_types(vec![
            PhpType::parse(&format!("array{{a: {large}}}")),
            PhpType::parse(&format!("array{{b: {large}, c: int}}")),
        ]);
        assert_eq!(joined.union_members().len(), 2);
    }

    /// A shape with optional entries is several shapes folded into one, so
    /// it counts against the limit even alone, and folds past it.
    #[test]
    fn runtime_join_folds_a_lone_shape_with_optional_entries_past_the_value_limit() {
        let shape = |optional: &str| {
            let entries: Vec<String> = (0..300).map(|i| format!("k{i}{optional}: int")).collect();
            PhpType::parse(&format!("array{{{}}}", entries.join(", ")))
        };
        assert_eq!(
            PhpType::join_runtime_value_types(vec![shape("?"), PhpType::null()]).to_string(),
            "array<string, int>|null"
        );
        assert!(!shapes_exceed_join_limit(&[shape("")]));
    }

    /// An array holding itself under two keys, forty levels deep, spells out
    /// a trillion entries and is built from forty shapes. Counting what it
    /// holds visits each of those once.
    #[test]
    fn shape_value_count_visits_a_shape_nested_in_itself_once() {
        let mut nested = PhpType::parse("array{leaf: int}");
        for _ in 0..40 {
            nested = PhpType::array_shape(vec![
                ShapeEntry {
                    key: Some("a".to_string()),
                    value_type: nested.clone(),
                    optional: false,
                },
                ShapeEntry {
                    key: Some("b".to_string()),
                    value_type: nested,
                    optional: false,
                },
            ]);
        }
        let holding = |key: &str| {
            PhpType::array_shape(vec![ShapeEntry {
                key: Some(key.to_string()),
                value_type: nested.clone(),
                optional: false,
            }])
        };
        assert!(!shapes_exceed_join_limit(&[holding("x"), holding("y")]));
    }

    /// An unsealed shape folds into the general array with the rest, its
    /// tail's keys and values beside the entries it lists.
    #[test]
    fn runtime_join_folds_unsealed_shapes_past_the_value_limit() {
        let shapes: Vec<PhpType> = (0..257)
            .map(|i| PhpType::parse(&format!("array{{v{i}: {i}, ...<int, bool>}}")))
            .collect();
        assert_eq!(
            PhpType::join_runtime_value_types(shapes).to_string(),
            "non-empty-array<string|int, int|bool>"
        );
    }

    /// The shapes a write leaves fold past the limit the way the shapes of
    /// a join do, and are joined as a docblock union is below it.
    #[test]
    fn written_shapes_fold_past_the_value_limit() {
        let shapes = |count: usize| -> Vec<PhpType> {
            (0..count)
                .map(|i| PhpType::parse(&format!("array{{a{i}: {i}, b{i}: 's'}}")))
                .collect()
        };
        assert_eq!(
            PhpType::union_of_written_shapes(shapes(128)),
            PhpType::union_joining_shapes(shapes(128))
        );
        assert_eq!(
            PhpType::union_of_written_shapes(shapes(129)).to_string(),
            "non-empty-array<string, int|string>"
        );
        // More shapes than the limit allows values are folded without being
        // compared pair by pair first.
        assert_eq!(
            PhpType::union_of_written_shapes(shapes(300)).to_string(),
            "non-empty-array<string, int|string>"
        );
        // A union a docblock spells out is left as written.
        assert_eq!(
            PhpType::union_joining_shapes(shapes(129))
                .union_members()
                .len(),
            129
        );
    }

    #[test]
    fn runtime_join_leaves_a_lone_large_shape_alone() {
        let entries: Vec<String> = (0..300).map(|i| format!("k{i}: int")).collect();
        let shape = PhpType::parse(&format!("array{{{}}}", entries.join(", ")));
        assert_eq!(
            PhpType::join_runtime_value_types(vec![shape.clone(), PhpType::int()]),
            PhpType::union(vec![shape, PhpType::int()])
        );
    }

    #[test]
    fn review_regression_runtime_join_absorbs_only_numeric_string_literals_into_numeric() {
        assert_eq!(
            PhpType::join_runtime_value_types(vec![
                PhpType::numeric(),
                PhpType::literal_string_raw("'1'"),
            ]),
            PhpType::numeric()
        );
        assert_eq!(
            PhpType::join_runtime_value_types(vec![
                PhpType::numeric(),
                PhpType::literal_string_raw("'x'"),
            ])
            .to_string(),
            "numeric|'x'"
        );
    }

    #[test]
    fn review_regression_semantic_dedup_keeps_unparseable_numeric_literals_distinct() {
        let overflow = PhpType::union(vec![
            PhpType::literal_int("9223372036854775808"),
            PhpType::literal_int("9223372036854775809"),
        ])
        .simplified();
        assert_eq!(overflow.union_members().len(), 2);

        let malformed = PhpType::union(vec![
            PhpType::literal_float("not-a-float"),
            PhpType::literal_float("still-not-a-float"),
        ])
        .simplified();
        assert_eq!(malformed.union_members().len(), 2);
    }

    #[test]
    fn closure_subtype_of_callable() {
        // Ensure Closure <: callable works in subtype check (case-insensitive).
        assert!(PhpType::named(atom("closure")).is_subtype_of(&PhpType::callable()));
    }
}

// ── Intersection distribution tests ─────────────────────────────────

mod distribute_tests {
    use super::*;

    #[test]
    fn distribute_simple() {
        // (A|B) & C → (A&C) | (B&C)
        let t = PhpType::intersection(vec![
            PhpType::union(vec![PhpType::named(atom("A")), PhpType::named(atom("B"))]),
            PhpType::named(atom("C")),
        ]);
        let d = t.distribute_intersection();
        if let TypeKind::Union(members) = &d.kind() {
            assert_eq!(members.len(), 2);
        } else {
            panic!("Expected Union, got {d:?}");
        }
    }

    #[test]
    fn distribute_no_union_unchanged() {
        let t = PhpType::intersection(vec![
            PhpType::named(atom("Foo")),
            PhpType::named(atom("Bar")),
        ]);
        let d = t.distribute_intersection();
        assert_eq!(d, t);
    }

    #[test]
    fn distribute_non_intersection_unchanged() {
        let t = PhpType::named(atom("Foo"));
        let d = t.distribute_intersection();
        assert_eq!(d, t);
    }

    #[test]
    fn distribute_two_unions() {
        // (A|B) & (C|D) → (A&C) | (A&D) | (B&C) | (B&D)
        let t = PhpType::intersection(vec![
            PhpType::union(vec![PhpType::named(atom("A")), PhpType::named(atom("B"))]),
            PhpType::union(vec![PhpType::named(atom("C")), PhpType::named(atom("D"))]),
        ]);
        let d = t.distribute_intersection();
        if let TypeKind::Union(members) = &d.kind() {
            assert_eq!(members.len(), 4, "Expected 4 members, got {d}");
        } else {
            panic!("Expected Union, got {d:?}");
        }
    }

    #[test]
    fn distribute_with_simplification() {
        // (A|A) & B → after distribution and simplification → A & B
        let t = PhpType::intersection(vec![
            PhpType::union(vec![PhpType::named(atom("A")), PhpType::named(atom("A"))]),
            PhpType::named(atom("B")),
        ]);
        let d = t.distribute_intersection();
        // The union (A|A) deduplicates to A, so the result should be A&B.
        assert!(
            matches!(d.kind(), TypeKind::Intersection(_)),
            "Expected Intersection, got {d:?}"
        );
    }
}

// ── Predicate tests ─────────────────────────────────────────────────

mod predicate_tests {
    use super::*;

    // ── is_bool ─────────────────────────────────────────────────

    #[test]
    fn is_bool_true_for_bool() {
        assert!(PhpType::bool().is_bool());
    }

    #[test]
    fn is_bool_true_for_boolean() {
        assert!(PhpType::named(atom("boolean")).is_bool());
    }

    #[test]
    fn is_bool_case_insensitive() {
        // `bool` is one of PHP's actual reserved type keywords, so no class
        // can ever be named `Bool` in any casing.
        assert!(PhpType::named(atom("Bool")).is_bool());
        assert!(PhpType::named(atom("BOOL")).is_bool());
    }

    #[test]
    fn is_bool_not_folded_for_uppercase_boolean() {
        // `boolean` is only a legacy alias, not a reserved keyword, so PHP
        // allows a class named `Boolean`; only the exact lowercase spelling
        // is the alias (see `is_lowercase_only_pseudo_type`).
        assert!(!PhpType::named(atom("Boolean")).is_bool());
        assert!(!PhpType::named(atom("BOOLEAN")).is_bool());
    }

    #[test]
    fn is_bool_nullable() {
        assert!(PhpType::nullable(PhpType::bool()).is_bool());
    }

    #[test]
    fn is_bool_false_for_int() {
        assert!(!PhpType::int().is_bool());
    }

    #[test]
    fn is_bool_false_for_true() {
        assert!(!PhpType::true_().is_bool());
    }

    // ── is_true ────────────────────────────────────────────────

    #[test]
    fn is_true_true_for_true() {
        assert!(PhpType::true_().is_true());
    }

    #[test]
    fn is_true_case_insensitive() {
        assert!(PhpType::named(atom("True")).is_true());
        assert!(PhpType::named(atom("TRUE")).is_true());
    }

    #[test]
    fn is_true_nullable() {
        assert!(PhpType::nullable(PhpType::true_()).is_true());
    }

    #[test]
    fn is_true_false_for_false() {
        assert!(!PhpType::false_().is_true());
    }

    #[test]
    fn is_true_false_for_bool() {
        assert!(!PhpType::bool().is_true());
    }

    // ── is_false ───────────────────────────────────────────────

    #[test]
    fn is_false_true_for_false() {
        assert!(PhpType::false_().is_false());
    }

    #[test]
    fn is_false_case_insensitive() {
        assert!(PhpType::named(atom("False")).is_false());
        assert!(PhpType::named(atom("FALSE")).is_false());
    }

    #[test]
    fn is_false_nullable() {
        assert!(PhpType::nullable(PhpType::false_()).is_false());
    }

    #[test]
    fn is_false_false_for_true() {
        assert!(!PhpType::true_().is_false());
    }

    #[test]
    fn is_false_false_for_bool() {
        assert!(!PhpType::bool().is_false());
    }

    // ── is_int ─────────────────────────────────────────────────

    #[test]
    fn is_int_true_for_int() {
        assert!(PhpType::int().is_int());
    }

    #[test]
    fn is_int_true_for_integer() {
        assert!(PhpType::named(atom("integer")).is_int());
    }

    #[test]
    fn is_int_case_insensitive() {
        // `int` is one of PHP's actual reserved type keywords, so no class
        // can ever be named `Int` in any casing.
        assert!(PhpType::named(atom("Int")).is_int());
        assert!(PhpType::named(atom("INT")).is_int());
    }

    #[test]
    fn is_int_not_folded_for_uppercase_integer() {
        // `integer` is only a legacy alias, not a reserved keyword, so PHP
        // allows a class named `Integer`; only the exact lowercase spelling
        // is the alias (see `is_lowercase_only_pseudo_type`).
        assert!(!PhpType::named(atom("Integer")).is_int());
        assert!(!PhpType::named(atom("INTEGER")).is_int());
    }

    #[test]
    fn is_int_nullable() {
        assert!(PhpType::nullable(PhpType::int()).is_int());
    }

    #[test]
    fn is_int_false_for_float() {
        assert!(!PhpType::float().is_int());
    }

    // ── is_string_type ─────────────────────────────────────────

    #[test]
    fn is_string_type_true_for_string() {
        assert!(PhpType::string().is_string_type());
    }

    #[test]
    fn is_string_type_case_insensitive() {
        assert!(PhpType::named(atom("String")).is_string_type());
        assert!(PhpType::named(atom("STRING")).is_string_type());
    }

    #[test]
    fn is_string_type_nullable() {
        assert!(PhpType::nullable(PhpType::string()).is_string_type());
    }

    #[test]
    fn is_string_type_false_for_int() {
        assert!(!PhpType::int().is_string_type());
    }

    #[test]
    fn is_string_type_false_for_class_string() {
        assert!(!PhpType::class_string(None).is_string_type());
    }

    // ── is_float ───────────────────────────────────────────────

    #[test]
    fn is_float_true_for_float() {
        assert!(PhpType::float().is_float());
    }

    #[test]
    fn is_float_true_for_double() {
        assert!(PhpType::named(atom("double")).is_float());
    }

    #[test]
    fn is_float_case_insensitive() {
        // `float` is one of PHP's actual reserved type keywords, so no class
        // can ever be named `Float` in any casing.
        assert!(PhpType::named(atom("Float")).is_float());
        assert!(PhpType::named(atom("FLOAT")).is_float());
    }

    #[test]
    fn is_float_not_folded_for_uppercase_double() {
        // `double` is only a legacy alias, not a reserved keyword, so PHP
        // allows a class named `Double`; only the exact lowercase spelling
        // is the alias (see `is_lowercase_only_pseudo_type`).
        assert!(!PhpType::named(atom("Double")).is_float());
        assert!(!PhpType::named(atom("DOUBLE")).is_float());
    }

    #[test]
    fn is_float_nullable() {
        assert!(PhpType::nullable(PhpType::float()).is_float());
    }

    #[test]
    fn is_float_false_for_int() {
        assert!(!PhpType::int().is_float());
    }

    // ── is_object ──────────────────────────────────────────────

    #[test]
    fn is_object_true_for_object() {
        assert!(PhpType::object().is_object());
    }

    #[test]
    fn is_object_case_insensitive() {
        assert!(PhpType::named(atom("Object")).is_object());
        assert!(PhpType::named(atom("OBJECT")).is_object());
    }

    #[test]
    fn is_object_nullable() {
        assert!(PhpType::nullable(PhpType::object()).is_object());
    }

    #[test]
    fn is_object_false_for_class() {
        assert!(!PhpType::named(atom("User")).is_object());
    }

    #[test]
    fn is_object_true_for_object_narrowed_by_an_accessory() {
        let narrowed =
            PhpType::intersection(vec![PhpType::object(), PhpType::has_method(atom("doFoo"))]);
        assert!(narrowed.is_object());
        assert_eq!(narrowed.to_string(), "object&hasMethod(doFoo)");
        assert!(narrowed.is_subtype_of(&PhpType::object()));
        assert!(!PhpType::object().is_subtype_of(&narrowed));
    }

    #[test]
    fn is_object_false_for_class_with_an_accessory() {
        let narrowed = PhpType::intersection(vec![
            PhpType::named(atom("User")),
            PhpType::has_method(atom("doFoo")),
        ]);
        assert!(!narrowed.is_object());
    }

    #[test]
    fn is_object_false_for_object_shape() {
        assert!(!PhpType::object_shape(vec![]).is_object());
    }

    // ── is_callable ────────────────────────────────────────────

    #[test]
    fn is_callable_true_for_callable() {
        assert!(PhpType::callable().is_callable());
    }

    #[test]
    fn is_callable_case_insensitive() {
        assert!(PhpType::named(atom("Callable")).is_callable());
        assert!(PhpType::named(atom("CALLABLE")).is_callable());
    }

    #[test]
    fn is_callable_true_for_closure() {
        assert!(PhpType::named(atom("Closure")).is_callable());
        assert!(PhpType::named(atom("closure")).is_callable());
    }

    #[test]
    fn is_callable_true_for_callable_variant() {
        let t = PhpType::callable_spec("callable", vec![], None);
        assert!(t.is_callable());
    }

    #[test]
    fn is_callable_true_for_closure_variant() {
        let t = PhpType::callable_spec("Closure", vec![], Some(PhpType::void()));
        assert!(t.is_callable());
    }

    #[test]
    fn is_callable_nullable() {
        assert!(PhpType::nullable(PhpType::callable()).is_callable());
        assert!(PhpType::nullable(PhpType::named(atom("Closure"))).is_callable());
    }

    #[test]
    fn is_callable_false_for_string() {
        assert!(!PhpType::string().is_callable());
    }

    // ── is_self_like ───────────────────────────────────────────

    #[test]
    fn is_self_like_true_for_self() {
        assert!(PhpType::self_().is_self_like());
    }

    #[test]
    fn is_self_like_true_for_static() {
        assert!(PhpType::static_().is_self_like());
    }

    #[test]
    fn is_self_like_true_for_this() {
        assert!(PhpType::named(atom("$this")).is_self_like());
    }

    #[test]
    fn is_self_like_true_for_parent() {
        assert!(PhpType::parent_().is_self_like());
    }

    #[test]
    fn is_self_like_case_insensitive() {
        assert!(PhpType::named(atom("Self")).is_self_like());
        assert!(PhpType::named(atom("STATIC")).is_self_like());
        assert!(PhpType::named(atom("Parent")).is_self_like());
    }

    #[test]
    fn is_self_like_nullable() {
        assert!(PhpType::nullable(PhpType::static_()).is_self_like());
    }

    #[test]
    fn is_self_like_false_for_class() {
        assert!(!PhpType::named(atom("User")).is_self_like());
    }

    #[test]
    fn is_self_like_false_for_int() {
        assert!(!PhpType::int().is_self_like());
    }

    #[test]
    fn is_self_ref_true_for_self() {
        assert!(PhpType::self_().is_self_ref());
    }

    #[test]
    fn is_self_ref_true_for_static() {
        assert!(PhpType::static_().is_self_ref());
    }

    #[test]
    fn is_self_ref_true_for_this() {
        assert!(PhpType::named(atom("$this")).is_self_ref());
    }

    #[test]
    fn is_self_ref_false_for_parent() {
        assert!(!PhpType::parent_().is_self_ref());
    }

    #[test]
    fn is_self_ref_case_insensitive() {
        assert!(PhpType::named(atom("SELF")).is_self_ref());
        assert!(PhpType::named(atom("Static")).is_self_ref());
    }

    #[test]
    fn is_self_ref_not_nullable() {
        assert!(!PhpType::nullable(PhpType::static_()).is_self_ref());
    }

    #[test]
    fn is_self_ref_false_for_class() {
        assert!(!PhpType::named(atom("Foo")).is_self_ref());
    }

    // ── is_bool/is_true/is_false for non-matching types ────────

    #[test]
    fn predicates_false_for_union() {
        let u = PhpType::union(vec![PhpType::int(), PhpType::string()]);
        assert!(!u.is_bool());
        assert!(!u.is_true());
        assert!(!u.is_false());
        assert!(!u.is_int());
        assert!(!u.is_string_type());
        assert!(!u.is_float());
        assert!(!u.is_object());
        assert!(!u.is_array_key());
        assert!(!u.is_callable());
        assert!(!u.is_self_like());
    }

    // ── is_array_key ───────────────────────────────────────────

    #[test]
    fn is_array_key_true_for_array_key() {
        assert!(PhpType::parse("array-key").is_array_key());
    }

    #[test]
    fn is_array_key_case_insensitive() {
        assert!(PhpType::parse("Array-Key").is_array_key());
        assert!(PhpType::parse("ARRAY-KEY").is_array_key());
    }

    #[test]
    fn is_array_key_nullable() {
        assert!(PhpType::parse("?array-key").is_array_key());
    }

    #[test]
    fn is_array_key_false_for_int() {
        assert!(!PhpType::parse("int").is_array_key());
    }

    #[test]
    fn is_array_key_false_for_string() {
        assert!(!PhpType::parse("string").is_array_key());
    }

    // ── is_iterable ────────────────────────────────────────────

    #[test]
    fn is_iterable_true_for_iterable() {
        assert!(PhpType::parse("iterable").is_iterable());
    }

    #[test]
    fn is_iterable_case_insensitive() {
        assert!(PhpType::parse("Iterable").is_iterable());
        assert!(PhpType::parse("ITERABLE").is_iterable());
    }

    #[test]
    fn is_iterable_nullable() {
        assert!(PhpType::parse("?iterable").is_iterable());
    }

    #[test]
    fn is_iterable_false_for_array() {
        assert!(!PhpType::parse("array").is_iterable());
    }

    #[test]
    fn is_iterable_false_for_iterator() {
        assert!(!PhpType::parse("Iterator").is_iterable());
    }

    // ── is_closure ─────────────────────────────────────────────

    #[test]
    fn is_closure_true_for_closure() {
        assert!(PhpType::parse("Closure").is_closure());
    }

    #[test]
    fn is_closure_true_for_fqn_closure() {
        assert!(PhpType::parse("\\Closure").is_closure());
    }

    #[test]
    fn is_closure_case_insensitive() {
        assert!(PhpType::parse("closure").is_closure());
        assert!(PhpType::parse("CLOSURE").is_closure());
    }

    #[test]
    fn is_closure_nullable() {
        assert!(PhpType::parse("?Closure").is_closure());
    }

    #[test]
    fn is_closure_callable_variant() {
        let ty = PhpType::callable_spec("Closure", vec![], Some(PhpType::void()));
        assert!(ty.is_closure());
    }

    #[test]
    fn is_closure_false_for_callable() {
        assert!(!PhpType::parse("callable").is_closure());
    }

    #[test]
    fn is_closure_false_for_string() {
        assert!(!PhpType::parse("string").is_closure());
    }

    // ── is_resource ────────────────────────────────────────────

    #[test]
    fn is_resource_true_for_resource() {
        assert!(PhpType::parse("resource").is_resource());
    }

    #[test]
    fn is_resource_not_folded_for_uppercase_resource() {
        // PHP has no `resource` type-hint at all, so `resource` is not a
        // reserved keyword in any casing; a project may legally declare a
        // class named `Resource`, so only the exact lowercase spelling is
        // the pseudo-type (see `is_lowercase_only_pseudo_type`).
        assert!(!PhpType::parse("Resource").is_resource());
        assert!(!PhpType::parse("RESOURCE").is_resource());
    }

    #[test]
    fn is_resource_nullable() {
        assert!(PhpType::parse("?resource").is_resource());
    }

    #[test]
    fn is_resource_false_for_string() {
        assert!(!PhpType::parse("string").is_resource());
    }

    // ── is_empty_sentinel ──────────────────────────────────────

    #[test]
    fn is_empty_sentinel_true() {
        assert!(PhpType::named(atom("__empty")).is_empty_sentinel());
        assert!(PhpType::empty_sentinel().is_empty_sentinel());
    }

    #[test]
    fn is_named_case_sensitive() {
        assert!(PhpType::named(atom("TModel")).is_named("TModel"));
        assert!(!PhpType::named(atom("TModel")).is_named("tmodel"));
        assert!(PhpType::int().is_named("int"));
        assert!(!PhpType::int().is_named("INT"));
    }

    #[test]
    fn is_named_false_for_non_named() {
        assert!(!PhpType::generic("list", vec![PhpType::int()]).is_named("list"));
        assert!(!PhpType::nullable(PhpType::named(atom("Foo"))).is_named("Foo"));
    }

    #[test]
    fn is_named_ci_case_insensitive() {
        assert!(PhpType::named(atom("stdClass")).is_named_ci("stdclass"));
        assert!(PhpType::named(atom("stdclass")).is_named_ci("stdClass"));
        assert!(!PhpType::named(atom("Foo")).is_named_ci("Bar"));
    }

    #[test]
    fn list_constructor() {
        let ty = PhpType::list(PhpType::string());
        assert_eq!(ty.to_string(), "list<string>");
    }

    #[test]
    fn generic_array_constructor() {
        let ty = PhpType::generic_array(PhpType::string(), PhpType::int());
        assert_eq!(ty.to_string(), "array<string, int>");
    }

    #[test]
    fn generic_array_val_constructor() {
        let ty = PhpType::generic_array_val(PhpType::int());
        assert_eq!(ty.to_string(), "array<int>");
    }

    #[test]
    fn is_empty_sentinel_false_for_regular() {
        assert!(!PhpType::parse("string").is_empty_sentinel());
        assert!(!PhpType::parse("").is_empty_sentinel());
    }

    #[test]
    fn is_string_literal_single_quoted() {
        assert!(PhpType::literal_string_raw("'hello'").is_string_literal());
    }

    #[test]
    fn is_string_literal_double_quoted() {
        assert!(PhpType::literal_string_raw("\"world\"").is_string_literal());
    }

    #[test]
    fn is_string_literal_false_for_int() {
        assert!(!PhpType::literal_int("42").is_string_literal());
    }

    #[test]
    fn is_string_literal_false_for_named() {
        assert!(!PhpType::named(atom("string")).is_string_literal());
    }

    #[test]
    fn is_int_literal_positive() {
        assert!(PhpType::literal_int("42").is_int_literal());
    }

    #[test]
    fn is_int_literal_negative() {
        assert!(PhpType::literal_int("-1").is_int_literal());
    }

    #[test]
    fn is_int_literal_false_for_string() {
        assert!(!PhpType::literal_string_raw("'hello'").is_int_literal());
    }

    #[test]
    fn is_int_literal_false_for_named() {
        assert!(!PhpType::named(atom("int")).is_int_literal());
    }
}

// ─── Parenthesized type parsing ─────────────────────────────────────

#[test]
fn parse_grouped_union_array() {
    // `(string|int)[]` should parse as Array(Union(string, int))
    let ty = PhpType::parse("(string|int)[]");
    assert!(
        matches!(ty.kind(), TypeKind::Array(inner) if matches!(inner.kind(), TypeKind::Union(_))),
        "expected Array(Union(...)), got: {:?}",
        ty
    );
}

#[test]
fn parse_parenthesized_callable() {
    // `(callable(): string)` should parse and unwrap the parens
    let ty = PhpType::parse("(callable(): string)");
    assert!(
        matches!(&ty.kind(), TypeKind::Callable { .. }),
        "expected Callable, got: {:?}",
        ty
    );
}

#[test]
fn parse_callable_return_string() {
    let ty = PhpType::parse("callable():string");
    assert!(
        matches!(&ty.kind(), TypeKind::Callable { .. }),
        "expected Callable, got: {:?}",
        ty
    );
}

/// `PhpType` is embedded millions of times over a large project (once per
/// parameter, return, and property type, plus every nested position inside
/// them), so its size is load-bearing for peak memory. It must stay a bare
/// handle: anything stored beside the pointer widens every slot in the
/// program.
#[test]
fn php_type_size_is_bounded() {
    assert_eq!(
        size_of::<PhpType>(),
        8,
        "PhpType grew past a single pointer — store the new data on \
         `TypeKind` instead, where it costs one copy per distinct type"
    );
    // `Arc`'s non-null niche keeps the optional form the same size, which is
    // what `MethodInfo`/`ParameterInfo` actually store.
    assert_eq!(size_of::<Option<PhpType>>(), size_of::<PhpType>());
    // One node per distinct type, so this is far less load-bearing than the
    // handle, but it still bounds the interner's own footprint.
    assert_eq!(
        size_of::<TypeKind>(),
        24,
        "TypeKind grew past two pointers plus a discriminant — box the new \
         variant's payload instead (see the type's Size doc comment)"
    );
}

/// Structural equality has to imply pointer equality, because `PartialEq`
/// is a pointer comparison. Every construction path must therefore go
/// through the interner.
#[test]
fn structurally_equal_types_share_one_allocation() {
    let parsed = PhpType::parse("array<int, Foo>|null");
    let built = PhpType::union(vec![
        PhpType::generic("array", vec![PhpType::int(), PhpType::named(atom("Foo"))]),
        PhpType::null(),
    ]);
    assert_eq!(parsed, built);
    assert!(std::ptr::eq(parsed.kind(), built.kind()));

    // Distinct forms must stay distinct.
    assert_ne!(parsed, PhpType::parse("array<int, Foo>"));
}

/// The table holds weak references, so a form nothing refers to any more is
/// reclaimed rather than leaked. `Raw` holds free-text parse fallbacks and
/// `Literal` holds source literals, so a server that re-analyses a file on
/// every keystroke would otherwise grow without bound.
///
/// Churns far more distinct forms than the table is allowed to end up
/// holding, rather than reading an exact count: other tests intern
/// concurrently in the same process.
#[test]
fn dropped_types_leave_the_interner() {
    const CHURN: usize = 20_000;

    let before = crate::php_type::interned_len();
    for i in 0..CHURN {
        // Each form is dropped before the next is built, so at most one of
        // them is ever live.
        let churned = PhpType::raw(format!("churn-{i}"));
        assert_eq!(churned.to_string(), format!("churn-{i}"));
    }
    let after = crate::php_type::interned_len();

    assert!(
        after < before + CHURN / 10,
        "interner grew from {before} to {after} across {CHURN} dropped \
         forms — dead entries are not being reclaimed"
    );
}

// ---------------------------------------------------------------------------
// Unmodelled PHPDoc pseudo-types
// ---------------------------------------------------------------------------

#[test]
fn unrecognized_hyphenated_spelling_becomes_mixed() {
    // Hyphens are not valid PHP identifier characters, so none of these can
    // name a class.  Keeping the spelling would send it through class
    // resolution, where it is qualified against the file's namespace and then
    // enforced as a type no value can satisfy.
    for spelling in [
        "static-closure",
        "static-pure-closure",
        "non-null-mixed",
        "arraylike-object",
    ] {
        assert_eq!(
            PhpType::parse(spelling),
            PhpType::mixed(),
            "{spelling} should degrade to mixed"
        );
    }
}

#[test]
fn unrecognized_hyphenated_generic_becomes_mixed() {
    for spelling in [
        "non-empty-associative-array<string, int>",
        "int-range<0, 255>",
    ] {
        assert_eq!(
            PhpType::parse(spelling),
            PhpType::mixed(),
            "{spelling} should degrade to mixed"
        );
    }
}

#[test]
fn modelled_hyphenated_keywords_keep_their_spelling() {
    // The degradation must not swallow the pseudo-types we do model.
    for spelling in [
        "non-empty-string",
        "positive-int",
        "class-string",
        "array-key",
        "non-empty-list",
        "int-mask-of<Foo::*>",
    ] {
        assert_ne!(
            PhpType::parse(spelling),
            PhpType::mixed(),
            "{spelling} is a keyword we model and must survive parsing"
        );
    }
}

#[test]
fn unmodelled_refinements_widen_to_the_type_they_refine() {
    // These spellings are recognized; the property each adds (literalness,
    // purity, having __toString) is not one we can decide, so each widens to
    // the type it refines rather than being enforced or thrown away.
    for (spelling, expected) in [
        ("literal-int", "int"),
        ("literal-float", "float"),
        ("stringable-object", "object"),
        ("pure-callable", "callable"),
        ("lowercase-callable-string", "callable-string"),
        ("uppercase-callable-string", "callable-string"),
        ("decimal-int-string", "numeric-string"),
        ("non-decimal-int-string", "string"),
    ] {
        assert_eq!(PhpType::parse(spelling).to_string(), expected, "{spelling}");
    }
    // `Closure` is a class, so the widened form has to be fully qualified or
    // it would be resolved against the docblock's own namespace.
    assert_eq!(PhpType::parse("pure-closure").to_string(), "\\Closure");
}

#[test]
fn pure_callable_specification_keeps_its_signature() {
    // Only the purity is unmodelled — the parameter and return types are not.
    assert_eq!(
        PhpType::parse("pure-callable(int): string").to_string(),
        "callable(int): string"
    );
}

// ---------------------------------------------------------------------------
// key-of / value-of evaluation
// ---------------------------------------------------------------------------

#[test]
fn key_of_concrete_shape_is_evaluated_at_parse_time() {
    // Nothing else runs before a declared type is enforced, so an operand that
    // is already concrete has to be projected here or every call site is
    // checked against a type expression instead of a set of values.
    assert_eq!(
        PhpType::parse("key-of<array{name: string, age: int}>").to_string(),
        "'name'|'age'"
    );
    assert_eq!(
        PhpType::parse("value-of<array{a: int, b: int}>").to_string(),
        "int"
    );
    assert_eq!(
        PhpType::parse("value-of<array{a: int, b: string}>").to_string(),
        "int|string"
    );
    assert_eq!(PhpType::parse("key-of<list<string>>").to_string(), "int");
    assert_eq!(
        PhpType::parse("key-of<array<string>>").to_string(),
        "array-key"
    );
    assert_eq!(PhpType::parse("key-of<string[]>").to_string(), "array-key");
}

#[test]
fn key_of_unevaluated_operand_survives_for_a_later_pass() {
    // A template that has not been substituted yet must stay a `key-of` so
    // `substitute` can finish the projection at the call site.
    assert!(matches!(
        PhpType::parse("key-of<T>").kind(),
        TypeKind::KeyOf(_)
    ));
    assert!(matches!(
        PhpType::parse("value-of<Config::MAP>").kind(),
        TypeKind::ValueOf(_)
    ));
}

#[test]
fn unevaluated_operators_widen_to_their_bounds() {
    // An operator whose operand we could not read is an unknown type, not an
    // empty one: `key-of` lands somewhere in `array-key`, `value-of` and an
    // index access anywhere at all.
    assert_eq!(
        PhpType::parse("key-of<T>")
            .unevaluated_operators_as_bounds()
            .to_string(),
        "array-key"
    );
    assert_eq!(
        PhpType::parse("value-of<T>")
            .unevaluated_operators_as_bounds()
            .to_string(),
        "mixed"
    );
    // Nested inside a wrapper, and left alone when there is nothing to widen.
    assert_eq!(
        PhpType::parse("list<key-of<T>>")
            .unevaluated_operators_as_bounds()
            .to_string(),
        "list<array-key>"
    );
    let concrete = PhpType::parse("list<string>");
    assert_eq!(concrete.unevaluated_operators_as_bounds(), concrete);
}

#[test]
fn mixed_is_found_wherever_it_reaches_the_top_level() {
    // `mixed` is the top type, so a union or nullable holding it holds
    // every value and reads as plain `mixed`.
    assert!(PhpType::mixed().contains_mixed());
    assert!(PhpType::parse("mixed|Foo").contains_mixed());
    assert!(PhpType::parse("?mixed").contains_mixed());
    assert!(PhpType::parse("int|mixed|string").contains_mixed());
    assert_eq!(
        PhpType::parse("mixed|Foo").contains_mixed(),
        PhpType::parse("mixed|Foo").simplified().is_mixed(),
        "the cheap answer must match the folded one"
    );
    // A `mixed` nested inside a type argument describes the members of a
    // container, not the container, so it does not reach the top level.
    assert!(!PhpType::parse("array<string, mixed>").contains_mixed());
    assert!(!PhpType::parse("Foo|null").contains_mixed());
    assert!(!PhpType::parse("int").contains_mixed());
}

#[test]
fn benevolence_is_invisible_to_readers_and_matchers() {
    let ty = PhpType::parse("__benevolent<string|false>");
    assert!(ty.is_benevolent());
    // Nothing downstream should be able to tell the difference: the marker
    // is a note about provenance, not a shape.
    assert_eq!(ty.to_string(), "string|false");
    assert!(matches!(ty.kind(), TypeKind::Union(members) if members.len() == 2));
    assert_eq!(ty.strip_benevolence(), PhpType::parse("string|false"));
}

#[test]
fn benevolence_needs_a_branch_to_be_lenient_about() {
    // A lone type has no failure branch to waive, so it is left untagged
    // rather than carrying a marker that can never mean anything.
    assert!(!PhpType::parse("__benevolent<Foo>").is_benevolent());
    assert!(!PhpType::benevolent(PhpType::string()).is_benevolent());
    assert!(PhpType::benevolent(PhpType::parse("string|false")).is_benevolent());
}

#[test]
fn benevolence_survives_a_rewrite() {
    let ty = PhpType::parse("__benevolent<Foo|false>");
    let resolved = ty.resolve_names(&|name| format!("App\\{name}"));
    assert!(
        resolved.is_benevolent(),
        "resolving names must not drop the marker, got {resolved:?}"
    );
    assert_eq!(resolved.to_string(), "App\\Foo|false");
    assert!(ty.shorten().is_benevolent());
}

#[test]
fn benevolence_survives_a_trip_through_text() {
    // The displayed form hides the marker, so text the type engine reads
    // back has to spell it.
    let ty = PhpType::parse("__benevolent<string|false>");
    assert_eq!(ty.to_reparseable_string(), "__benevolent<string|false>");
    assert!(PhpType::parse(&ty.to_reparseable_string()).is_benevolent());

    let nested = PhpType::parse("array<int, __benevolent<string|false>>|null");
    let spelled = nested.to_reparseable_string();
    assert_eq!(spelled, "array<int, __benevolent<string|false>>|null");
    assert_eq!(PhpType::parse(&spelled).to_reparseable_string(), spelled);

    let plain = PhpType::parse("array<string, int|false>|null");
    assert_eq!(plain.to_reparseable_string(), plain.to_string());
}

#[test]
fn a_union_inside_an_intersection_keeps_its_parentheses() {
    let ty = PhpType::parse("(FunctionNode|MethodNode)&MockObject");
    assert_eq!(ty.to_string(), "(FunctionNode|MethodNode)&MockObject");
    // Without the parentheses `&` would bind tighter than `|` on the way
    // back in, dropping the intersection from the first branch.
    assert_eq!(PhpType::parse(&ty.to_string()), ty);
}

#[test]
fn a_union_drops_repeated_alternatives() {
    let user = PhpType::named(atom("App\\Entity\\User"));
    assert_eq!(
        PhpType::union(vec![PhpType::string(), user.clone(), PhpType::string()]).to_string(),
        "string|App\\Entity\\User"
    );
    assert_eq!(
        PhpType::union(vec![
            PhpType::null(),
            PhpType::string(),
            PhpType::array(),
            PhpType::null(),
        ])
        .to_string(),
        "null|string|array"
    );
    // Type names are case-insensitive, so a differently-spelled repeat is
    // still a repeat — but a literal payload's case is part of its value.
    assert_eq!(
        PhpType::union(vec![PhpType::named(atom("String")), PhpType::string()]).to_string(),
        "String"
    );
    assert_eq!(
        PhpType::union(vec![
            PhpType::literal_string_raw("'A'"),
            PhpType::literal_string_raw("'a'"),
        ])
        .to_string(),
        "'A'|'a'"
    );
    // A union left with one alternative is that alternative.
    assert_eq!(
        PhpType::union(vec![PhpType::string(), PhpType::string()]),
        PhpType::string()
    );
}

#[test]
fn a_native_declaration_rules_out_the_alternatives_it_forbids() {
    let inherited = PhpType::parse("array<string, mixed>|list<mixed>|string");
    assert_eq!(
        inherited
            .without_alternatives_the_native_type_forbids(&PhpType::array())
            .unwrap()
            .to_string(),
        "array<string, mixed>|list<mixed>"
    );
    // A nullable native type keeps the null half.
    assert_eq!(
        inherited
            .without_alternatives_the_native_type_forbids(&PhpType::parse("?string"))
            .unwrap()
            .to_string(),
        "string"
    );
    // A class name spans no single value domain (it may be `Traversable`,
    // `Stringable`, or invokable), so it survives whatever the native type
    // says while its unmistakably-scalar sibling does not.
    assert_eq!(
        PhpType::parse("Traversable|string")
            .without_alternatives_the_native_type_forbids(&PhpType::array())
            .unwrap()
            .to_string(),
        "Traversable"
    );
    // `object`, `callable`, and `iterable` are equally cross-cutting on the
    // native side, so a declaration naming one rules out nothing.
    assert_eq!(
        inherited
            .without_alternatives_the_native_type_forbids(&PhpType::parse("iterable"))
            .unwrap()
            .to_string(),
        inherited.to_string()
    );
    // A native `float` still accepts the `int` a body may produce.
    assert_eq!(
        PhpType::parse("int|float|string")
            .without_alternatives_the_native_type_forbids(&PhpType::float())
            .unwrap()
            .to_string(),
        "int|float"
    ); // A lone alternative the native type forbids leaves nothing.
    assert_eq!(
        PhpType::string().without_alternatives_the_native_type_forbids(&PhpType::array()),
        None
    );
}

#[test]
fn truthy_mixed_is_non_empty_mixed_until_rejoined_with_every_falsy_value() {
    let truthy = PhpType::mixed().truthy_type().unwrap();
    assert_eq!(truthy.to_string(), "non-empty-mixed");
    assert_eq!(truthy.truthiness(), Some(true));
    assert_eq!(truthy.falsy_type(), None);
    // The two sides of an `if ($x)` make up `mixed` again.
    let falsy = PhpType::mixed().falsy_type().unwrap();
    assert_eq!(
        PhpType::union(vec![truthy.clone(), falsy]).simplified(),
        PhpType::mixed()
    );
    // A falsy value the other side does not hold keeps it truthy-only.
    assert_eq!(
        PhpType::union(vec![truthy.clone(), PhpType::null()])
            .simplified()
            .to_string(),
        "non-empty-mixed|null"
    );
    // Removing an entry may leave an empty array behind.
    assert_eq!(truthy.after_element_unset(None), PhpType::mixed());
}

#[test]
fn truthy_type_strips_null_from_every_nullable_union_member() {
    // A lone nullable member loses its `null` the same way a bare `?T`
    // passed directly to `truthy_type` does.
    assert_eq!(
        PhpType::parse("?int|?bool|?string|?DateTime")
            .truthy_type()
            .unwrap()
            .to_string(),
        "int|true|non-falsy-string|DateTime"
    );
    // A member that is certainly falsy on its own (`null`, `false`) is
    // dropped outright rather than surviving as an empty type.
    assert_eq!(
        PhpType::parse("null|false|?int")
            .truthy_type()
            .unwrap()
            .to_string(),
        "int"
    );
    // A union that is entirely falsy has no truthy half at all.
    assert_eq!(PhpType::parse("null|false").truthy_type(), None);
    // A `void` result is `null` at runtime, so it is dropped the same way.
    assert_eq!(
        PhpType::parse("void|string")
            .truthy_type()
            .unwrap()
            .to_string(),
        "non-falsy-string"
    );
}

#[test]
fn falsy_type_keeps_only_what_the_skipped_branch_could_hold() {
    // Each member keeps only its falsy values, and every nullable member
    // keeps its `null`.
    assert_eq!(
        PhpType::parse("?int|?bool|?string|?DateTime")
            .falsy_type()
            .unwrap()
            .to_string(),
        "0|false|''|'0'|null"
    );
    // An object is truthy whatever it holds, so it is dropped outright.
    assert_eq!(
        PhpType::parse("DateTime|string")
            .falsy_type()
            .unwrap()
            .to_string(),
        "''|'0'"
    );
    // A union that is entirely truthy has no falsy half at all.
    assert_eq!(PhpType::parse("true|DateTime").falsy_type(), None);
    assert_eq!(PhpType::parse("int<1, 5>").falsy_type(), None);
    assert_eq!(PhpType::parse("non-zero-int").falsy_type(), None);
    let falsy = |ty: &str| PhpType::parse(ty).falsy_type().unwrap().to_string();
    assert_eq!(falsy("int<0, max>"), "0");
    assert_eq!(falsy("non-empty-string"), "'0'");
    assert_eq!(falsy("list<int>|null"), "array{}|null");
    assert_eq!(falsy("mixed"), "0|0.0|''|'0'|array{}|false|null");
}

#[test]
fn int_widens_to_float_for_compatibility_but_not_for_union_simplification() {
    // `int` accepts wherever `float` is expected (PHP's silent int→float
    // coercion), but the two remain distinct scalar domains: simplifying
    // `int|float` must not collapse it down to `float` the way a genuine
    // same-domain refinement (`positive-int|int` → `int`) does.
    assert_eq!(
        PhpType::parse("int|float").simplified().to_string(),
        "int|float"
    );
    assert_eq!(
        PhpType::parse("positive-int|float")
            .simplified()
            .to_string(),
        "positive-int|float"
    );
}

#[test]
fn keyed_list_reads_as_its_list_but_keeps_its_keys() {
    let list = PhpType::parse("non-empty-list<1|2>");
    let two = PhpType::keyed_list(list.clone(), 2);
    let three = PhpType::keyed_list(list.clone(), 3);
    assert_eq!(two.to_string(), "non-empty-list<1|2>");
    assert_eq!(
        two.list_key_type().map(ToString::to_string).as_deref(),
        Some("0|1")
    );
    assert_eq!(two.iterable_key_type().unwrap().to_string(), "0|1");
    assert!(!two.equivalent(&three));
    assert!(!two.equivalent(&list));
    assert!(two.is_subtype_of(&three));
    assert!(!three.is_subtype_of(&two));
    assert!(two.is_subtype_of(&list));
    assert!(!list.is_subtype_of(&two));
}

#[test]
fn keyed_lists_of_the_same_values_share_their_keys_in_a_union() {
    let list = PhpType::parse("non-empty-list<1|2>");
    let two = PhpType::keyed_list(list.clone(), 2);
    let three = PhpType::keyed_list(list.clone(), 3);
    for joined in [
        PhpType::union(vec![two.clone(), three.clone()]),
        PhpType::join_runtime_value_types(vec![two.clone(), three.clone()]),
    ] {
        assert_eq!(joined.to_string(), "non-empty-list<1|2>");
        assert_eq!(
            joined.list_key_type().map(ToString::to_string).as_deref(),
            Some("0|1|2")
        );
    }
    // A list that may hold any number of keys takes the tag away.
    let untagged = PhpType::union(vec![two, list]);
    assert_eq!(untagged.to_string(), "non-empty-list<1|2>");
    assert!(untagged.list_key_type().is_none());
}

#[test]
fn possibly_empty_array_form_reverses_the_non_empty_form() {
    for (non_empty, possibly_empty) in [
        ("non-empty-array", "array"),
        ("non-empty-list", "list"),
        ("non-empty-array<mixed>", "array<mixed>"),
        ("non-empty-array<int, string>", "array<int, string>"),
        ("non-empty-list<string>", "list<string>"),
    ] {
        let ty = PhpType::parse(non_empty);
        assert_eq!(ty.possibly_empty_array_form().to_string(), possibly_empty);
        assert_eq!(PhpType::parse(possibly_empty).non_empty_array_form(), ty);
    }
    // A type that already holds `[]`, and a shape, whose entries say
    // whether it can be empty, come back unchanged.
    for unchanged in ["array<int>", "list<int>", "array{a: int}", "string"] {
        let ty = PhpType::parse(unchanged);
        assert_eq!(ty.possibly_empty_array_form(), ty);
    }
}

#[test]
fn an_int_range_is_truthy_when_it_leaves_zero_out() {
    for (range, truthiness) in [
        ("int<1, max>", Some(true)),
        ("int<min, -1>", Some(true)),
        ("int<0, 0>", Some(false)),
        ("int<0, max>", None),
        ("int<-5, 5>", None),
    ] {
        assert_eq!(PhpType::parse(range).truthiness(), truthiness, "{range}");
    }
}

#[test]
fn the_empty_string_rejoins_a_refined_string_without_its_non_empty_half() {
    for (refined, whole) in [
        ("non-empty-string", "string"),
        ("lowercase-string&non-empty-string", "lowercase-string"),
        ("non-empty-string&uppercase-string", "uppercase-string"),
        ("literal-string&non-empty-string", "literal-string"),
    ] {
        let joined = PhpType::join_runtime_value_types(vec![
            PhpType::literal_string_value(""),
            PhpType::parse(refined),
        ]);
        assert_eq!(joined.to_string(), whole, "'' joined with {refined}");
    }
    // `'0'` is missing from a non-falsy string, so `''` does not make it a
    // whole `string` again.
    let joined = PhpType::join_runtime_value_types(vec![
        PhpType::literal_string_value(""),
        PhpType::parse("non-falsy-string"),
    ]);
    assert_eq!(joined.to_string(), "''|non-falsy-string");
}

#[test]
fn a_shape_whose_value_is_a_union_joins_into_an_array_holding_each_member() {
    let joined = PhpType::join_runtime_value_types(vec![
        PhpType::parse("array{int<min, -1>|int<1, max>}"),
        PhpType::parse("null|0|array<int>"),
    ]);
    assert_eq!(joined.to_string(), "null|0|array<int>");
}

#[test]
fn a_subtracted_mixed_spells_what_it_rules_out() {
    let without_null = PhpType::subtracted(PhpType::mixed(), &PhpType::null());
    assert_eq!(without_null.to_string(), "mixed~null");
    assert!(without_null.is_mixed());
    let without_more = PhpType::subtracted(without_null, &PhpType::parse("array{}"));
    assert_eq!(without_more.to_string(), "mixed~(null|array{})");
    assert_eq!(
        PhpType::subtracted(PhpType::int(), &PhpType::null()),
        PhpType::int()
    );
}

#[test]
fn a_subtracted_mixed_holds_every_value_but_those_it_rules_out() {
    let without_null = PhpType::subtracted(PhpType::mixed(), &PhpType::null());
    assert!(PhpType::int().is_subtype_of(&without_null));
    assert!(!PhpType::null().is_subtype_of(&without_null));
    assert!(!PhpType::parse("?int").is_subtype_of(&without_null));
    assert!(!PhpType::mixed().is_subtype_of(&without_null));
    assert!(without_null.is_subtype_of(&PhpType::mixed()));
    assert!(!without_null.accepts_null());
    let without_string = PhpType::subtracted(PhpType::mixed(), &PhpType::string());
    assert!(!crate::php_type::values_disjoint(
        &without_null,
        &without_string
    ));
    assert!(crate::php_type::values_disjoint(
        &without_null,
        &PhpType::null()
    ));
}

#[test]
fn a_union_gives_a_subtracted_mixed_back_what_a_sibling_holds() {
    let without_null = PhpType::subtracted(PhpType::mixed(), &PhpType::null());
    let with_null = PhpType::union(vec![without_null.clone(), PhpType::null()]).simplified();
    assert_eq!(with_null, PhpType::mixed());
    let with_int = PhpType::union(vec![without_null.clone(), PhpType::int()]).simplified();
    assert_eq!(with_int, without_null);
    assert_eq!(without_null.clone().or_null(), PhpType::mixed());
}

// ---------------------------------------------------------------------------
// Closure binding
// ---------------------------------------------------------------------------

fn static_closure(kind: &str) -> PhpType {
    PhpType::callable_type(CallableType {
        kind: atom(kind),
        params: Vec::new(),
        return_type: Some(PhpType::void()),
        templates: Vec::new(),
        binding: ClosureBinding::Static,
    })
}

#[test]
fn static_closure_displays_as_phpstan_shows_it() {
    assert_eq!(
        static_closure("Closure").to_string(),
        "static-Closure(): void"
    );
    assert_eq!(
        static_closure("\\Closure").to_string(),
        "static-Closure(): void"
    );
    assert_eq!(
        PhpType::union(vec![static_closure("Closure"), PhpType::null()]).to_string(),
        "(static-Closure(): void)|null"
    );
    // Only a closure is marked: a `callable` says nothing about `$this`.
    assert_eq!(static_closure("callable").to_string(), "callable(): void");
}

#[test]
fn static_closure_is_written_as_a_plain_closure() {
    let nested = PhpType::array_of(PhpType::union(vec![
        static_closure("Closure"),
        PhpType::null(),
    ]));
    assert_eq!(
        nested.without_closure_binding().to_string(),
        "array<(Closure(): void)|null>"
    );
    assert_eq!(
        nested.to_reparseable_string(),
        "array<(Closure(): void)|null>"
    );
}
