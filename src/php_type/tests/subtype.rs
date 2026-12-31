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
    let is_subtype = |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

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
    let is_subtype = |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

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
    let is_subtype = |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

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
    let is_subtype = |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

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
    let is_subtype = |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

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
    let is_subtype = |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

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
    let is_subtype = |sub: &str, sup: &str| PhpType::parse(sub).is_subtype_of(&PhpType::parse(sup));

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
        !PhpType::parse("array{name: string, age: int}").is_subtype_of(&PhpType::parse("string[]"))
    );
}

#[test]
fn array_shape_with_int_keys_subtype_of_array_int_mixed() {
    // Positional entries have int keys.
    assert!(
        PhpType::parse("array{string, int}").is_subtype_of(&PhpType::parse("array<int, mixed>"))
    );
}

#[test]
fn generic_array_is_subtype_of_array() {
    assert!(PhpType::parse("array<int, string>").is_subtype_of(&PhpType::array()));
}

#[test]
fn generic_array_covariance() {
    assert!(
        PhpType::parse("array<int, string>").is_subtype_of(&PhpType::parse("array<int, string>"))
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
    assert!(PhpType::parse("list<string>").is_subtype_of(&PhpType::parse("array<int, string>")));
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
    assert!(!PhpType::parse("array<int, string>").is_subtype_of(&PhpType::parse("list<string>")));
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
    assert!(PhpType::parse("class-string<User>").is_subtype_of(&PhpType::parse("class-string")));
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
    assert!(PhpType::parse("callable(): int").is_subtype_of(&PhpType::parse("callable(): float")));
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
    assert!(PhpType::literal_string_raw("'0.00'").is_subtype_of(&PhpType::parse("numeric-string")));
}

#[test]
fn literal_integer_string_is_subtype_of_numeric_string() {
    assert!(PhpType::literal_string_raw("'42'").is_subtype_of(&PhpType::parse("numeric-string")));
}

#[test]
fn literal_non_numeric_string_is_not_subtype_of_numeric_string() {
    assert!(
        !PhpType::literal_string_raw("'hello'").is_subtype_of(&PhpType::parse("numeric-string"))
    );
}

#[test]
fn literal_empty_string_is_not_subtype_of_non_empty_string() {
    assert!(!PhpType::literal_string_raw("''").is_subtype_of(&PhpType::parse("non-empty-string")));
}

#[test]
fn literal_non_empty_string_is_subtype_of_non_empty_string() {
    assert!(
        PhpType::literal_string_raw("'foo'").is_subtype_of(&PhpType::parse("non-empty-string"))
    );
}

#[test]
fn literal_string_is_subtype_of_truthy_string() {
    assert!(PhpType::literal_string_raw("'foo'").is_subtype_of(&PhpType::parse("truthy-string")));
}

#[test]
fn literal_zero_string_is_not_subtype_of_truthy_string() {
    assert!(!PhpType::literal_string_raw("'0'").is_subtype_of(&PhpType::parse("truthy-string")));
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

#[test]
fn int_range_is_subtype_of_a_union_covering_it() {
    let range = PhpType::int_range("0", "3");
    for covering in [
        "0|1|2|3",
        "3|1|0|2|null",
        "int<0, 1>|int<2, 5>",
        "0|positive-int",
    ] {
        assert!(range.is_subtype_of(&PhpType::parse(covering)), "{covering}");
    }
    for short in ["0|1|3", "1|2|3", "0|1|2", "0|1|2|'3'", "string|null"] {
        assert!(!range.is_subtype_of(&PhpType::parse(short)), "{short}");
    }
    let open = PhpType::int_range("0", "max");
    assert!(open.is_subtype_of(&PhpType::parse("0|int<1, max>")));
    assert!(!open.is_subtype_of(&PhpType::parse("0|int<1, 9>")));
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
    assert!(PhpType::int_range("1", "max").is_subtype_of(&PhpType::named(atom("positive-int"))));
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
    assert!(PhpType::int_range("min", "-1").is_subtype_of(&PhpType::named(atom("negative-int"))));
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
        !PhpType::int_range("-1", "max").is_subtype_of(&PhpType::named(atom("non-negative-int")))
    );
}

#[test]
fn int_range_0_max_is_not_subtype_of_positive_int() {
    // 0..max includes 0 which is not positive
    assert!(!PhpType::int_range("0", "max").is_subtype_of(&PhpType::named(atom("positive-int"))));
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
    assert!(PhpType::named(atom("positive-int")).is_subtype_of(&PhpType::int_range("0", "max")));
}

#[test]
fn negative_int_is_subtype_of_int_range_min_neg1() {
    assert!(PhpType::named(atom("negative-int")).is_subtype_of(&PhpType::int_range("min", "-1")));
}

#[test]
fn positive_int_is_not_subtype_of_int_range_min_neg1() {
    assert!(!PhpType::named(atom("positive-int")).is_subtype_of(&PhpType::int_range("min", "-1")));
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
        !PhpType::named(atom("positive-int")).is_subtype_of(&PhpType::named(atom("negative-int")))
    );
}

// ── non-zero-int subtyping ──────────────────────────────────────

#[test]
fn positive_int_is_subtype_of_non_zero_int() {
    assert!(
        PhpType::named(atom("positive-int")).is_subtype_of(&PhpType::named(atom("non-zero-int")))
    );
}

#[test]
fn negative_int_is_subtype_of_non_zero_int() {
    assert!(
        PhpType::named(atom("negative-int")).is_subtype_of(&PhpType::named(atom("non-zero-int")))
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
    assert!(PhpType::int_range("1", "max").is_subtype_of(&PhpType::named(atom("non-zero-int"))));
}

#[test]
fn int_range_min_neg1_is_subtype_of_non_zero_int() {
    assert!(PhpType::int_range("min", "-1").is_subtype_of(&PhpType::named(atom("non-zero-int"))));
}

#[test]
fn int_range_0_max_is_not_subtype_of_non_zero_int() {
    // includes 0
    assert!(!PhpType::int_range("0", "max").is_subtype_of(&PhpType::named(atom("non-zero-int"))));
}

#[test]
fn int_range_neg5_5_is_not_subtype_of_non_zero_int() {
    // includes 0
    assert!(!PhpType::int_range("-5", "5").is_subtype_of(&PhpType::named(atom("non-zero-int"))));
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
