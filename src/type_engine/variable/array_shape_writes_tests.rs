use super::{
    ArrayWriteKey, merge_array_plus, merge_keyed_type, merge_nested_array_write, merge_push_type,
    normalize_array_key_type,
};
use crate::atom::atom;
use crate::php_type::{PhpType, ShapeEntry};

#[test]
fn collection_key_normalization_preserves_non_numeric_string_domains() {
    assert_eq!(
        normalize_array_key_type(&PhpType::parse("class-string<Foo>")),
        Some(PhpType::parse("class-string<Foo>"))
    );
    assert_eq!(
        normalize_array_key_type(&PhpType::parse("interface-string<Foo>")),
        Some(PhpType::parse("interface-string<Foo>"))
    );
    assert_eq!(
        normalize_array_key_type(&PhpType::parse("class-string")),
        Some(PhpType::parse("class-string"))
    );
    assert_eq!(
        normalize_array_key_type(&PhpType::string())
            .unwrap()
            .to_string(),
        "string"
    );
    assert_eq!(
        normalize_array_key_type(&PhpType::named(atom("number"))),
        Some(PhpType::int())
    );
    assert_eq!(
        normalize_array_key_type(&PhpType::named(atom("Number"))),
        None
    );
    // `\x38` decodes to `"8"`, a canonical decimal integer key, once
    // escapes are decoded.
    assert_eq!(
        normalize_array_key_type(&PhpType::literal_string_raw("\"\\x38\""))
            .unwrap()
            .to_string(),
        "int"
    );
}

/// An append lands on every alternative a union of shapes holds, and the
/// results join as two paths' shapes do: the one that only adds an entry to
/// another folds into it, and one whose entries hold other values stays
/// apart, so the type remembers which value sits at which index. An
/// optional integer key leaves the next index open, so the append takes
/// each index it can land on instead of widening.
#[test]
fn appends_to_a_union_of_shapes_join_like_branches() {
    let append = |base: &str, value: &str| {
        merge_nested_array_write(
            &PhpType::parse(base),
            &[ArrayWriteKey::Append],
            &PhpType::parse(value),
            false,
        )
        .to_string()
    };

    assert_eq!(append("array{}|array{1}", "2"), "array{2}|array{1, 2}");
    assert_eq!(append("array{}|array{2}", "2"), "array{2, 1?: 2}");
    // Index 1 holds either the entry that was there or the appended one.
    assert_eq!(
        append("array{0: 1|2, 1?: 2}", "3"),
        "array{1|2, 2|3, 2?: 3}"
    );
    assert_eq!(
        append("array{name: string, 0?: int}", "bool"),
        "array{name: string, 0: int|bool, 1?: bool}"
    );
    // Shapes whose keys neither contain the other's stay apart.
    assert_eq!(
        append("array{a: int}|array{b: string}", "bool"),
        "array{a: int, bool}|array{b: string, bool}"
    );
}

/// An element write refines what the variable already tracks. It never
/// leaves a tracked shape untouched, and never rebuilds a keyed array as a
/// shape that claims the written key is the only one there.
#[test]
fn element_writes_refine_the_type_they_are_written_into() {
    let write = |base: &str, keys: Vec<ArrayWriteKey>, value: &str| {
        merge_nested_array_write(&PhpType::parse(base), &keys, &PhpType::parse(value), false)
            .to_string()
    };
    let shape = |key: &str| ArrayWriteKey::Shape(key.to_string());

    // An append lands on the next free integer key, keeping the keys the
    // shape already tracks.
    assert_eq!(
        write("array{name: string}", vec![ArrayWriteKey::Append], "User"),
        "array{name: string, User}"
    );
    assert_eq!(
        write("array{5: string}", vec![ArrayWriteKey::Append], "User"),
        "array{5: string, 6: User}"
    );
    // The same append one level down refines that entry rather than
    // leaving the value it was initialised with. The entry is a literal's
    // positional shape, and a straight-line append keeps its arity,
    // extending it by the one entry PHP appends.
    assert_eq!(
        write(
            "array{rows: array{'first'}}",
            vec![shape("rows"), ArrayWriteKey::Append],
            "string",
        ),
        "array{rows: array{'first', string}}"
    );
    // A dynamic key may land on any entry or on one beyond them, so each
    // entry may hold the written value and the rest of the array holds it.
    assert_eq!(
        write(
            "array{name: string}",
            vec![ArrayWriteKey::Keyed {
                key_type: PhpType::string(),
                slot: None,
                existing: false,
                built: false,
            }],
            "int",
        ),
        "array{name: string|int, ...<string, int>}"
    );
    // A written-out integer key the shape already spells out updates that
    // entry in place, the same as a positional slot would.
    assert_eq!(
        write(
            "array{1: string, 2: int}",
            vec![ArrayWriteKey::Keyed {
                key_type: PhpType::int(),
                slot: Some(1),
                existing: false,
                built: false,
            }],
            "string",
        ),
        "array{1: string, 2: int}"
    );
    // A keyed array keeps its key and value types through a literal-key
    // write, which lists the written entry beside them, and through an
    // append.
    assert_eq!(
        write("array<string, int>", vec![shape("name")], "int"),
        "array{name: int, ...<string, int>}"
    );
    assert_eq!(
        write("array<string, int>", vec![ArrayWriteKey::Append], "int"),
        "non-empty-array<string|int, int>"
    );
    // An auto-vivified level starts from what the base says sits there.
    // The written key is non-empty afterwards, and the entries the write
    // did not touch keep the wider `list<string>`.
    assert_eq!(
        write(
            "array<string, list<string>>",
            vec![shape("words"), ArrayWriteKey::Append],
            "string",
        ),
        "array{words: non-empty-list<string>, ...<string, list<string>>}"
    );
}

/// A written-out integer the shape does not have yet adds that slot, and a
/// write below a key the array is known to have replaces the element it
/// started from rather than joining it, so the added slot can be read back
/// as present.
#[test]
fn integer_key_writes_add_the_slot_to_the_shape_they_reach() {
    let write = |base: &str, keys: Vec<ArrayWriteKey>, value: &str| {
        merge_nested_array_write(&PhpType::parse(base), &keys, &PhpType::parse(value), false)
            .to_string()
    };
    let slot = |index: usize| ArrayWriteKey::Keyed {
        key_type: PhpType::literal_int(index.to_string()),
        slot: Some(index),
        existing: false,
        built: false,
    };

    assert_eq!(
        write("array{string, bool}", vec![slot(2)], "int"),
        "array{string, bool, int}"
    );
    assert_eq!(
        write("array{string, bool}", vec![slot(5)], "int"),
        "array{string, bool, 5: int}"
    );
    assert_eq!(write("array{}", vec![slot(0)], "int"), "array{int}");
    assert_eq!(
        write(
            "array<string, array{string, bool, string}>",
            vec![
                ArrayWriteKey::Keyed {
                    key_type: PhpType::string(),
                    slot: None,
                    existing: true,
                    built: false,
                },
                slot(3),
            ],
            "array{'I'}",
        ),
        "non-empty-array<string, array{string, bool, string, array{'I'}}>"
    );
}

/// A write below a key that may add an entry lands on one entry, which the
/// array held or the write created, and the entries it does not name keep
/// what they held. So an entry may hold the written key alone, or every key
/// but it, and every entry holds at least one of them.
#[test]
fn a_write_below_a_key_that_may_add_an_entry_leaves_the_others_as_they_were() {
    let write = |base: &str, keys: Vec<ArrayWriteKey>, value: &str| {
        merge_nested_array_write(&PhpType::parse(base), &keys, &PhpType::parse(value), false)
            .to_string()
    };
    let key = |existing: bool, built: bool| ArrayWriteKey::Keyed {
        key_type: PhpType::int(),
        slot: None,
        existing,
        built,
    };

    assert_eq!(
        write(
            "array<int, array{add: list<string>}>",
            vec![
                key(false, false),
                ArrayWriteKey::Shape("del".to_string()),
                ArrayWriteKey::Append,
            ],
            "'x'",
        ),
        "non-empty-array<int, non-empty-array{add?: list<string>, del?: array{'x'}}>"
    );
    // A generic element takes in what a write into it leaves anyway, so the
    // written element stands for every entry.
    assert_eq!(
        write(
            "array<int, list<string>>",
            vec![key(false, false), ArrayWriteKey::Append],
            "'x'",
        ),
        "non-empty-array<int, non-empty-list<string>>"
    );
    // An entry the path is known to have joins the written one, unless an
    // earlier write on the path built it and this one completes it.
    let nested = |built: bool| {
        write(
            "non-empty-array<int, non-empty-array<int, array{bar: 1}>>",
            vec![
                key(true, built),
                key(true, built),
                ArrayWriteKey::Shape("baz".to_string()),
            ],
            "2",
        )
    };
    assert_eq!(
        nested(false),
        "non-empty-array<int, non-empty-array<int, array{bar: 1}|array{bar: 1, baz: 2}>>"
    );
    assert_eq!(
        nested(true),
        "non-empty-array<int, non-empty-array<int, array{bar: 1, baz: 2}>>"
    );
}

/// A write below a dynamic key lands on one entry of a shape, and the
/// entries it does not land on keep what they held.
#[test]
fn a_nested_write_through_a_dynamic_key_keeps_the_shape_entries_it_misses() {
    let write = |base: &str, value: &str| {
        let keys = vec![
            ArrayWriteKey::Keyed {
                key_type: PhpType::string(),
                slot: None,
                existing: false,
                built: false,
            },
            ArrayWriteKey::Append,
        ];
        merge_nested_array_write(&PhpType::parse(base), &keys, &PhpType::parse(value), false)
            .to_string()
    };

    assert_eq!(
        write("array{a: array{}, b: array{}}", "Foo"),
        "array{a: array{}|array{Foo}, b: array{}|array{Foo}, ...<string, array{Foo}>}"
    );
    // An empty shape has no entries for the write to miss.
    assert_eq!(
        write("array{}", "Foo"),
        "non-empty-array<string, array{Foo}>"
    );
}

/// A union of shapes is one of them at runtime, so a write lands in each
/// alternative rather than folding them all into one generic pair.
#[test]
fn a_write_into_a_union_of_shapes_updates_each_shape() {
    let slot = ArrayWriteKey::Keyed {
        key_type: PhpType::literal_int("3"),
        slot: Some(3),
        existing: false,
        built: false,
    };
    assert_eq!(
        merge_nested_array_write(
            &PhpType::parse("list{'a', bool, 'c'}|array{int, bool, int}"),
            &[slot],
            &PhpType::parse("list<string>"),
            false,
        )
        .to_string(),
        "list{'a', bool, 'c', list<string>}|array{int, bool, int, list<string>}"
    );
}

/// A write through a key that is one of a few literals gives one shape per
/// key, each spelling out the whole array. Once those would hold more than a
/// join keeps apart, the keys become optional entries of the one shape
/// instead, which is what keeps a large array's own keys.
#[test]
fn a_write_through_literal_keys_stops_fanning_out_at_the_join_limit() {
    let key = ArrayWriteKey::Keyed {
        key_type: PhpType::parse("'x'|'y'"),
        slot: None,
        existing: false,
        built: false,
    };
    let write = |entries: usize| {
        let base: Vec<String> = (0..entries).map(|i| format!("k{i}: int")).collect();
        merge_nested_array_write(
            &PhpType::parse(&format!("array{{{}}}", base.join(", "))),
            std::slice::from_ref(&key),
            &PhpType::string(),
            false,
        )
    };

    assert_eq!(
        write(2).to_string(),
        "array{k0: int, k1: int, x: string}|array{k0: int, k1: int, y: string}"
    );

    let large = write(128);
    assert_eq!(large.union_members().len(), 1);
    let entries = large.shape_entries().expect("still one shape");
    assert_eq!(entries.len(), 130);
    assert!(entries[..128].iter().all(|entry| !entry.optional));
    assert!(entries[128..].iter().all(|entry| entry.optional));
}

/// A write lands in every alternative of a union of shapes, and each write
/// through a key that is one of two literals doubles them. Past the limit a
/// join keeps apart they fold into one general array, so a run of such
/// writes settles instead of growing with each one.
#[test]
fn repeated_writes_through_literal_keys_settle() {
    let mut array = PhpType::array_shape(Vec::new());
    let mut sizes = Vec::new();
    for write in 0..12 {
        let key = ArrayWriteKey::Keyed {
            key_type: PhpType::parse(&format!("'a{write}'|'b{write}'")),
            slot: None,
            existing: false,
            built: false,
        };
        array = merge_nested_array_write(&array, &[key], &PhpType::string(), false);
        sizes.push(array.union_members().len());
    }
    assert_eq!(sizes[..5], [2, 4, 8, 16, 32]);
    assert_eq!(array.to_string(), "non-empty-array<string, string>");
}

/// A straight-line `[]` append keeps the shape's arity and the exact value
/// it wrote, the same as an array literal's own entries — only a write
/// inside a loop body (`in_loop: true`) widens straight to the list it is
/// building, since the fixed-point walk cannot know how many times the
/// statement actually runs.
#[test]
fn straight_line_append_keeps_the_shape_and_its_literals() {
    assert_eq!(
        merge_nested_array_write(
            &PhpType::array_shape(Vec::new()),
            &[ArrayWriteKey::Append],
            &PhpType::literal_string_raw("'one'"),
            false,
        ),
        PhpType::array_shape(vec![ShapeEntry {
            key: None,
            value_type: PhpType::literal_string_raw("'one'"),
            optional: false,
        }])
    );

    let literal_entry = |value_type: PhpType| ShapeEntry {
        key: None,
        value_type,
        optional: false,
    };
    let three_literals = PhpType::array_shape(vec![
        literal_entry(PhpType::literal_int("1")),
        literal_entry(PhpType::literal_int("2")),
        literal_entry(PhpType::literal_int("3")),
    ]);
    assert_eq!(
        merge_nested_array_write(
            &three_literals,
            &[ArrayWriteKey::Append],
            &PhpType::null(),
            false,
        ),
        PhpType::array_shape(vec![
            literal_entry(PhpType::literal_int("1")),
            literal_entry(PhpType::literal_int("2")),
            literal_entry(PhpType::literal_int("3")),
            literal_entry(PhpType::null()),
        ])
    );

    // The same append, marked as sitting inside a loop body, cannot know
    // how many times it actually runs, so it widens straight to the list
    // instead of growing the shape by one entry per re-walk.
    assert_eq!(
        merge_nested_array_write(
            &three_literals,
            &[ArrayWriteKey::Append],
            &PhpType::null(),
            true
        )
        .to_string(),
        "non-empty-list<1|2|3|null>"
    );
}

/// `+` unions two shapes key by key, and positional entries have keys —
/// the index they sit at.
#[test]
fn array_plus_unions_positional_entries_by_index() {
    let plus = |lhs: &str, rhs: &str| {
        merge_array_plus(&PhpType::parse(lhs), &PhpType::parse(rhs)).to_string()
    };

    assert_eq!(
        plus("list{int, string}", "list{float}"),
        "list{int, string}"
    );
    assert_eq!(
        plus("list{int}", "list{float, string}"),
        "list{int, string}"
    );
    assert_eq!(
        plus("array{int, string}", "array{slot: Pen}"),
        "array{int, string, slot: Pen}"
    );
    assert_eq!(
        plus("array{name: string}", "array{Pen}"),
        "array{name: string, 0: Pen}"
    );
}

/// A shape added to an array whose keys are spelled out adds the keys it
/// lists, not every `string` or `int`.
#[test]
fn array_plus_keeps_a_literal_key_domain() {
    let plus = |lhs: &str, rhs: &str| {
        merge_array_plus(&PhpType::parse(lhs), &PhpType::parse(rhs)).to_string()
    };

    assert_eq!(
        plus("array<'a'|'b', int>", "array{a?: int, b?: int}"),
        "array<'a'|'b', int>"
    );
    assert_eq!(
        plus("array<'a'|'b', int>", "array{c: string}"),
        "array<'a'|'b'|'c', int|string>"
    );
    assert_eq!(
        plus("array<'a'|'b', int>", "array{}|array{a: int}"),
        "array<'a'|'b', int>"
    );
    assert_eq!(
        plus("array<'a'|'b', int>", "array{}"),
        "array<'a'|'b', int>"
    );
    assert_eq!(
        plus("array<string, int>", "array{c: int}"),
        "array<string, int>"
    );
    assert_eq!(
        plus("array<int, int>", "array{c: int}"),
        "array<int|string, int>"
    );
}

#[test]
fn mutable_collection_merges_normalize_complete_existing_domains() {
    assert_eq!(
        merge_push_type(
            &PhpType::parse("list<'existing'>"),
            &PhpType::literal_string_raw("'new'").widen_scalar_literals(),
        ),
        PhpType::parse("list<string>")
    );
    // A key domain spelled out as literals stays one, gaining the new key.
    assert_eq!(
        merge_keyed_type(
            &PhpType::parse("array<'existing-key', 'existing-value'>"),
            &PhpType::literal_string_raw("'new-key'"),
            &PhpType::literal_string_raw("'new-value'"),
        ),
        PhpType::parse("array<'existing-key'|'new-key', string>")
    );
    assert_eq!(
        merge_keyed_type(
            &PhpType::parse("array<string, 'existing-value'>"),
            &PhpType::literal_string_raw("'new-key'"),
            &PhpType::literal_string_raw("'new-value'"),
        ),
        PhpType::parse("array<string, string>")
    );
    assert_eq!(
        merge_keyed_type(
            &PhpType::parse("list<'existing-value'>"),
            &PhpType::literal_string_raw("'named-key'"),
            &PhpType::literal_string_raw("'new-value'"),
        ),
        // A list's keys count up from zero, and stay that way beside the
        // new string key.
        PhpType::parse("array<int<0, max>|string, string>")
    );
}
