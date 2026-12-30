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
        PhpType::union(vec![PhpType::literal_int("1"), PhpType::literal_int("0x1"),]).simplified(),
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
        PhpType::join_runtime_value_types(vec![PhpType::int(), PhpType::named(atom("integer")),]),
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
    let next =
        PhpType::join_runtime_value_types(vec![joined.clone(), PhpType::parse("array{v300: 300}")]);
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

/// Two branches writing another value under an unknown key leave one shape,
/// not one per branch.
#[test]
fn written_shapes_merge_the_tails_of_unsealed_shapes() {
    let shape = |text: &str| PhpType::parse(text);
    assert_eq!(
        PhpType::union_of_written_shapes(
            vec![
                shape("array{offset: int, ...<string, int>}"),
                shape("array{offset: int, ...<string, bool>}"),
            ],
            false
        ),
        shape("array{offset: int, ...<string, int|bool>}")
    );
    // Listing a key the other does not is what tells the two apart, unless
    // they come from two branches or a loop writes them again.
    assert_eq!(
        PhpType::union_of_written_shapes(
            vec![
                shape("array{offset: int, size: int, ...<string, int>}"),
                shape("array{offset: int, ...<string, bool>}"),
            ],
            false
        )
        .union_members()
        .len(),
        2
    );
    let either = vec![
        shape("array{offset: int, size: int, ...<string, int>}"),
        shape("array{offset: int, ...<string, bool>}"),
    ];
    let folded = shape("array{offset: int, size?: int|bool, ...<string, int|bool>}");
    assert_eq!(
        PhpType::union_of_written_shapes(either.clone(), true),
        folded
    );
    let mut branches = either;
    PhpType::join_shape_alternatives(&mut branches, &[0, 1]);
    assert_eq!(branches, [folded]);
    // A union a docblock spells out keeps the two apart.
    assert_eq!(
        PhpType::union_joining_shapes(vec![
            shape("array{offset: int, ...<string, int>}"),
            shape("array{offset: int, ...<string, bool>}"),
        ])
        .union_members()
        .len(),
        2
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
        PhpType::union_of_written_shapes(shapes(128), false),
        PhpType::union_joining_shapes(shapes(128))
    );
    assert_eq!(
        PhpType::union_of_written_shapes(shapes(129), false).to_string(),
        "non-empty-array<string, int|string>"
    );
    // More shapes than the limit allows values are folded without being
    // compared pair by pair first.
    assert_eq!(
        PhpType::union_of_written_shapes(shapes(300), false).to_string(),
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
