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
