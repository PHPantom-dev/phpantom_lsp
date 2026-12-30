use super::docblock::is_navigable_type;
use super::extraction::{extract_symbol_map, extract_symbol_map_with_resolved_names};
use super::*;

mod framework;
mod lookup;

/// Pair a map with the source it was extracted from, for the subject-text
/// assertions below.
fn mapped<'a>(map: &SymbolMap, php: &'a str) -> MappedSource<'a> {
    map.source(php)
        .expect("the map under test was extracted from this text")
}

// ── is_navigable_type tests ─────────────────────────────────────────

#[test]
fn scalar_types_are_not_navigable() {
    assert!(!is_navigable_type("int"));
    assert!(!is_navigable_type("string"));
    assert!(!is_navigable_type("bool"));
    assert!(!is_navigable_type("void"));
    assert!(!is_navigable_type("null"));
    assert!(!is_navigable_type("mixed"));
    assert!(!is_navigable_type("array"));
    assert!(!is_navigable_type("callable"));
    assert!(!is_navigable_type("float"));
    assert!(!is_navigable_type("never"));
    assert!(!is_navigable_type("iterable"));
    assert!(!is_navigable_type("true"));
    assert!(!is_navigable_type("false"));
    assert!(!is_navigable_type("resource"));
    assert!(!is_navigable_type("object"));
}

#[test]
fn class_names_are_navigable() {
    assert!(is_navigable_type("Foo"));
    assert!(is_navigable_type("Collection"));
    assert!(is_navigable_type("App\\Models\\User"));
    assert!(is_navigable_type("ResponseInterface"));
}

#[test]
fn case_insensitive_scalar_check() {
    assert!(!is_navigable_type("INT"));
    assert!(!is_navigable_type("String"));
    assert!(!is_navigable_type("BOOL"));
}

#[test]
fn empty_name_is_not_navigable() {
    assert!(!is_navigable_type(""));
}

// ── extract_symbol_map integration tests ────────────────────────────

fn parse_and_extract(php: &str) -> SymbolMap {
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    extract_symbol_map(program, php)
}

fn parse_and_extract_semantic(php: &str) -> SymbolMap {
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let resolved = resolver.resolve(program);
    let owned = crate::names::OwnedResolvedNames::from_resolved(&resolved);
    extract_symbol_map_with_resolved_names(program, php, &owned)
}

#[test]
fn a_map_refuses_to_pair_with_a_different_revision() {
    let php = "<?php\n$service->handle();\n";
    let map = parse_and_extract(php);
    assert!(map.source(php).is_some());

    // Every shape of "different text" the same URI can be handed: an
    // edited buffer, and a Blade template whose map describes the far
    // longer virtual PHP it lowers to.
    assert!(map.source("<?php\n$svc->handle();\n").is_none());
    assert!(map.source("<?php\n").is_none());
    assert!(
        map.source(&format!("{php}// appended\n")).is_none(),
        "a longer revision is a different revision too"
    );
}

#[test]
fn class_declaration_produces_class_declaration() {
    let php = "<?php\nclass Foo {}\n";
    let map = parse_and_extract(php);
    let hit = map.lookup(php.find("Foo").unwrap() as u32);
    assert!(hit.is_some());
    if let SymbolKind::ClassDeclaration { ref name } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassDeclaration, got {:?}", hit.unwrap().kind);
    }
}

#[test]
fn extends_produces_class_reference() {
    let php = "<?php\nclass Foo extends Bar {}\n";
    let map = parse_and_extract(php);
    let bar_offset = php.find("Bar").unwrap() as u32;
    let hit = map.lookup(bar_offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Bar");
    } else {
        panic!("Expected ClassReference for Bar");
    }
}

#[test]
fn extends_fqn_sets_is_fqn() {
    let php = "<?php\nclass Foo extends \\App\\Bar {}\n";
    let map = parse_and_extract(php);
    // Find "\\App\\Bar" — the `\` at the start
    let fqn_offset = php.find("\\App\\Bar").unwrap() as u32;
    let hit = map.lookup(fqn_offset);
    assert!(hit.is_some(), "Should have a span at the FQN");
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "App\\Bar");
        assert!(is_fqn, "FQN should be marked as is_fqn");
    } else {
        panic!(
            "Expected ClassReference for FQN, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn implements_produces_class_reference() {
    let php = "<?php\nclass Foo implements Baz, Qux {}\n";
    let map = parse_and_extract(php);

    let baz_offset = php.find("Baz").unwrap() as u32;
    let hit = map.lookup(baz_offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Baz");
    } else {
        panic!("Expected ClassReference for Baz");
    }

    let qux_offset = php.find("Qux").unwrap() as u32;
    let hit = map.lookup(qux_offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Qux");
    } else {
        panic!("Expected ClassReference for Qux");
    }
}

#[test]
fn variable_produces_variable_span() {
    let php = "<?php\nfunction test() { $foo = 1; }\n";
    let map = parse_and_extract(php);
    let offset = php.find("$foo").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some());
    if let SymbolKind::Variable { ref name } = hit.unwrap().kind {
        assert_eq!(name, "foo");
    } else {
        panic!("Expected Variable");
    }
}

#[test]
fn function_call_produces_function_call_span() {
    let php = "<?php\nfunction test() { strlen('hello'); }\n";
    let map = parse_and_extract(php);
    let offset = php.find("strlen").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some());
    if let SymbolKind::FunctionCall { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "strlen");
    } else {
        panic!("Expected FunctionCall, got {:?}", hit.unwrap().kind);
    }
}

#[test]
fn method_call_produces_member_access() {
    let php = "<?php\nclass Foo { function test() { $this->bar(); } }\n";
    let map = parse_and_extract(php);
    let bar_offset = php.find("bar").unwrap() as u32;
    let hit = map.lookup(bar_offset);
    assert!(hit.is_some());
    if let SymbolKind::MemberAccess {
        ref subject_text,
        ref member_name,
        is_static,
        is_method_call,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "bar");
        assert_eq!(subject_text.as_str(mapped(&map, php)), "$this");
        assert!(!is_static);
        assert!(is_method_call);
    } else {
        panic!("Expected MemberAccess");
    }
}

#[test]
fn static_method_call_produces_member_access() {
    let php = "<?php\nclass Foo { function test() { self::create(); } }\n";
    let map = parse_and_extract(php);
    let offset = php.find("create").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some());
    if let SymbolKind::MemberAccess {
        ref subject_text,
        ref member_name,
        is_static,
        is_method_call,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "create");
        assert_eq!(subject_text.as_str(mapped(&map, php)), "self");
        assert!(is_static);
        assert!(is_method_call);
    } else {
        panic!("Expected MemberAccess");
    }
}

#[test]
fn property_access_produces_member_access() {
    let php = "<?php\nclass Foo { function test() { $this->name; } }\n";
    let map = parse_and_extract(php);
    let arrow_pos = php.find("->name").unwrap();
    let name_offset = (arrow_pos + 2) as u32;
    let hit = map.lookup(name_offset);
    assert!(hit.is_some());
    if let SymbolKind::MemberAccess {
        ref member_name,
        is_method_call,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "name");
        assert!(!is_method_call);
    } else {
        panic!("Expected MemberAccess");
    }
}

#[test]
fn type_hint_produces_class_reference() {
    let php = "<?php\nfunction test(Foo $x): Bar { }\n";
    let map = parse_and_extract(php);

    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassReference for Foo");
    }

    let bar_offset = php.find("Bar").unwrap() as u32;
    let hit = map.lookup(bar_offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Bar");
    } else {
        panic!("Expected ClassReference for Bar");
    }
}

#[test]
fn scalar_type_hint_not_in_map() {
    let php = "<?php\nfunction test(int $x): string { }\n";
    let map = parse_and_extract(php);

    let int_offset = php.find("int").unwrap() as u32;
    assert!(map.lookup(int_offset).is_none());

    let string_offset = php.find("string").unwrap() as u32;
    assert!(map.lookup(string_offset).is_none());
}

#[test]
fn new_expression_produces_class_reference() {
    let php = "<?php\nfunction test() { $x = new Foo(); }\n";
    let map = parse_and_extract(php);
    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassReference for Foo");
    }
}

#[test]
fn catch_type_produces_class_reference() {
    let php = "<?php\ntry {} catch (RuntimeException $e) {}\n";
    let map = parse_and_extract(php);
    let offset = php.find("RuntimeException").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "RuntimeException");
    } else {
        panic!("Expected ClassReference");
    }
}

#[test]
fn self_keyword_produces_self_static_parent() {
    let php = "<?php\nclass Foo { function test(): self { } }\n";
    let map = parse_and_extract(php);
    let offset = php.find("self").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some());
    if let SymbolKind::SelfStaticParent(kind) = &hit.unwrap().kind {
        assert_eq!(*kind, SelfStaticParentKind::Self_);
    } else {
        panic!("Expected SelfStaticParent");
    }
}

#[test]
fn whitespace_offset_returns_none() {
    let php = "<?php\nclass Foo    {}\n";
    let map = parse_and_extract(php);
    let foo_end = php.find("Foo").unwrap() + 3;
    let hit = map.lookup((foo_end + 1) as u32);
    assert!(hit.is_none());
}

#[test]
fn string_interior_not_navigable() {
    let php = "<?php\n$x = 'SomeClass';\n";
    let map = parse_and_extract(php);
    let some_offset = php.find("SomeClass").unwrap() as u32;
    let hit = map.lookup(some_offset);
    if let Some(span) = hit
        && let SymbolKind::ClassReference { .. } = &span.kind
    {
        panic!("Should not produce ClassReference inside a string literal");
    }
}

#[test]
fn chained_method_call_subject_text() {
    let php = "<?php\nclass Foo { function test() { $this->getService()->find(); } }\n";
    let map = parse_and_extract(php);
    let find_offset = php.find("find").unwrap() as u32;
    let hit = map.lookup(find_offset);
    assert!(hit.is_some());
    if let SymbolKind::MemberAccess {
        ref subject_text,
        ref member_name,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "find");
        assert_eq!(
            subject_text.as_str(mapped(&map, php)),
            "$this->getService()"
        );
    } else {
        panic!("Expected MemberAccess");
    }
}

#[test]
fn a_class_constant_argument_keeps_its_name_in_the_subject_text() {
    let php = "<?php\n$factory->create(ResultFactory::TYPE_JSON, Foo::class)->setData([]);\n";
    let map = parse_and_extract(php);
    let source = mapped(&map, php);
    let texts: Vec<_> = member_subjects(&map, "setData")
        .iter()
        .map(|s| s.as_str(source))
        .collect();
    assert_eq!(
        texts,
        ["$factory->create(ResultFactory::TYPE_JSON, Foo::class)"]
    );
}

/// A branching argument is whichever of its operands the condition picks.
#[test]
fn a_branching_argument_keeps_every_operand_in_the_subject_text() {
    for (argument, expected) in [
        ("$f ? $a : null", "$f ? $a : null"),
        ("$a ?? $b ?? 'x'", "$a ?? $b ?? 'x'"),
        ("$a ?: ($b ?? 'x')", "$a ?: ($b ?? 'x')"),
        ("isset($a, $b) ? 1 : 2", "isset($a, $b) ? 1 : 2"),
        // A return type's colon must not pass for the ternary's.
        ("$f ? fn(): A => $a : null", "$f ? (fn(): A => $a) : null"),
        // A leading `...` would read as an unpacked argument.
        ("(include $a) ? 1 : 2", "(...) ? 1 : 2"),
        (
            "match ($a) { 1, 2 => $b, default => include $c }",
            "match ($a) { 1, 2 => $b, default => ... }",
        ),
        ("$a ?? throw new E('x')", "$a ?? throw new E('x')"),
        ("$a ?: exit(1)", "$a ?: exit"),
    ] {
        let php = format!("<?php\npick({argument})->go();\n");
        let map = parse_and_extract(&php);
        let source = mapped(&map, &php);
        let texts: Vec<_> = member_subjects(&map, "go")
            .iter()
            .map(|s| s.as_str(source))
            .collect();
        assert_eq!(texts, [format!("pick({expected})")]);
    }
}

/// The member-access spans named `member`, in source order.
fn member_subjects<'a>(map: &'a SymbolMap, member: &str) -> Vec<&'a SubjectText> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::MemberAccess {
                subject_text,
                member_name,
                ..
            } if member_name == member => Some(subject_text),
            _ => None,
        })
        .collect()
}

#[test]
fn chain_links_share_one_subject_text() {
    let php = concat!(
        "<?php\n",
        "$db->insert('t')\n",
        "    ->fields(['a', 'b'])\n",
        "    ->values([1, 'x'])\n",
        "    ->values(row: [2, 'y'])\n",
        "    ->values([3, 'z']);\n",
    );
    let map = parse_and_extract(php);
    let source = mapped(&map, php);
    let base = "$db->insert('t')->fields(['a', 'b'])";
    let subjects = member_subjects(&map, "values");
    let texts: Vec<_> = subjects.iter().map(|s| s.as_str(source)).collect();
    assert_eq!(
        texts,
        [
            base.to_string(),
            format!("{base}->values([1, 'x'])"),
            format!("{base}->values([1, 'x'])->values(row: [2, 'y'])"),
        ]
    );
    // Every link written across lines slices one rendering of the chain
    // rather than holding its own copy of everything before it.
    let shared: Vec<_> = subjects
        .iter()
        .map(|subject| match subject {
            SubjectText::Owned { text, .. } => text,
            other => panic!("expected a stored subject, got {other:?}"),
        })
        .collect();
    assert!(
        shared
            .windows(2)
            .all(|w| std::sync::Arc::ptr_eq(w[0], w[1]))
    );
    assert!(shared[0].len() < texts.iter().map(|text| text.len()).sum::<usize>());

    let calls: Vec<_> = map
        .call_sites
        .iter()
        .filter(|site| site.call_expression.ends_with("->values"))
        .map(|site| {
            (
                site.call_expression,
                site.named_arg_names.iter().collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        calls,
        [
            (format!("{base}->values").as_str(), vec![]),
            (
                format!("{base}->values([1, 'x'])->values").as_str(),
                vec!["row"]
            ),
            (
                format!("{base}->values([1, 'x'])->values(row: [2, 'y'])->values").as_str(),
                vec![]
            ),
        ]
    );
}

#[test]
fn chain_written_as_rendered_slices_the_source() {
    let php = "<?php\n$a->b()->c->d($x)->e();\n";
    let map = parse_and_extract(php);
    let [subject] = member_subjects(&map, "e")[..] else {
        panic!("expected one `e` access");
    };
    assert!(matches!(subject, SubjectText::Range { .. }), "{subject:?}");
    assert_eq!(subject.as_str(mapped(&map, php)), "$a->b()->c->d($x)");
}

#[test]
fn chain_links_past_a_dynamic_property_have_no_subject() {
    let php = "<?php\n$a->b()->{$p . 'x'}->c()->d();\n";
    let map = parse_and_extract(php);
    let source = mapped(&map, php);
    assert_eq!(member_subjects(&map, "c")[0].as_str(source), "");
    assert_eq!(member_subjects(&map, "d")[0].as_str(source), "");
}

#[test]
fn class_constant_access_produces_member_access() {
    let php = "<?php\nclass Foo { function test() { self::MY_CONST; } }\n";
    let map = parse_and_extract(php);
    let offset = php.find("MY_CONST").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some());
    if let SymbolKind::MemberAccess {
        ref member_name,
        is_static,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "MY_CONST");
        assert!(is_static);
    } else {
        panic!("Expected MemberAccess");
    }
}

#[test]
fn trait_use_produces_class_reference() {
    let php = "<?php\nclass Foo { use SomeTrait; }\n";
    let map = parse_and_extract(php);
    let offset = php.find("SomeTrait").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "SomeTrait");
    } else {
        panic!("Expected ClassReference");
    }
}

#[test]
fn docblock_param_class_reference() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    /**\n",
        "     * @param UserService $service\n",
        "     * @return ResponseInterface\n",
        "     */\n",
        "    public function test($service) {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let user_service_offset = php.find("UserService").unwrap() as u32;
    let hit = map.lookup(user_service_offset);
    assert!(hit.is_some(), "Should find UserService in docblock");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "UserService");
    } else {
        panic!("Expected ClassReference for UserService");
    }

    let response_offset = php.find("ResponseInterface").unwrap() as u32;
    let hit = map.lookup(response_offset);
    assert!(hit.is_some(), "Should find ResponseInterface in docblock");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "ResponseInterface");
    } else {
        panic!("Expected ClassReference for ResponseInterface");
    }
}

#[test]
fn docblock_scalar_param_not_navigable() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @param string $name\n",
        " */\n",
        "function test($name) {}\n",
    );
    let map = parse_and_extract(php);
    let string_offset = php.find("string").unwrap() as u32;
    let hit = map.lookup(string_offset);
    if let Some(span) = hit
        && let SymbolKind::ClassReference { .. } = &span.kind
    {
        panic!("Scalar type 'string' should not produce a ClassReference");
    }
}

#[test]
fn nullable_type_hint_produces_class_reference() {
    let php = "<?php\nfunction test(?Foo $x) {}\n";
    let map = parse_and_extract(php);
    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassReference for nullable Foo");
    }
}

#[test]
fn interface_declaration_produces_declaration() {
    let php = "<?php\ninterface Serializable {}\n";
    let map = parse_and_extract(php);
    let offset = php.find("Serializable").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassDeclaration { ref name } = hit.unwrap().kind {
        assert_eq!(name, "Serializable");
    } else {
        panic!("Expected ClassDeclaration, got {:?}", hit.unwrap().kind);
    }
}

#[test]
fn enum_declaration_produces_declaration() {
    let php = "<?php\nenum Color { case Red; case Blue; }\n";
    let map = parse_and_extract(php);
    let offset = php.find("Color").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassDeclaration { ref name } = hit.unwrap().kind {
        assert_eq!(name, "Color");
    } else {
        panic!("Expected ClassDeclaration, got {:?}", hit.unwrap().kind);
    }
}

#[test]
fn enum_case_produces_member_declaration() {
    let php = "<?php\nenum Color { case Red; case Blue; }\n";
    let map = parse_and_extract(php);

    // Unit enum case `Red`
    let red_offset = php.find("Red").unwrap() as u32;
    let hit = map.lookup(red_offset);
    assert!(hit.is_some(), "Expected a symbol span for enum case Red");
    if let SymbolKind::MemberDeclaration {
        ref name,
        is_static,
        is_method,
    } = hit.unwrap().kind
    {
        assert!(!is_method, "An enum case is not a method");
        assert_eq!(name, "Red");
        assert!(is_static, "Enum cases are accessed statically");
    } else {
        panic!(
            "Expected MemberDeclaration for enum case Red, got {:?}",
            hit.unwrap().kind
        );
    }

    // Unit enum case `Blue`
    let blue_offset = php.find("Blue").unwrap() as u32;
    let hit = map.lookup(blue_offset);
    assert!(hit.is_some(), "Expected a symbol span for enum case Blue");
    if let SymbolKind::MemberDeclaration {
        ref name,
        is_static,
        is_method,
    } = hit.unwrap().kind
    {
        assert!(!is_method, "An enum case is not a method");
        assert_eq!(name, "Blue");
        assert!(is_static, "Enum cases are accessed statically");
    } else {
        panic!(
            "Expected MemberDeclaration for enum case Blue, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn backed_enum_case_produces_member_declaration() {
    let php = "<?php\nenum TaskType: int { case Task = 1; case Issue = 2; }\n";
    let map = parse_and_extract(php);

    let issue_offset = php.find("Issue").unwrap() as u32;
    let hit = map.lookup(issue_offset);
    assert!(
        hit.is_some(),
        "Expected a symbol span for backed enum case Issue"
    );
    if let SymbolKind::MemberDeclaration {
        ref name,
        is_static,
        is_method,
    } = hit.unwrap().kind
    {
        assert!(!is_method, "An enum case is not a method");
        assert_eq!(name, "Issue");
        assert!(is_static, "Enum cases are accessed statically");
    } else {
        panic!(
            "Expected MemberDeclaration for backed enum case Issue, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn closure_param_type_hint() {
    let php = "<?php\n$f = function(Foo $x): Bar {};\n";
    let map = parse_and_extract(php);

    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassReference for Foo");
    }
}

#[test]
fn instanceof_rhs_produces_class_reference() {
    let php = "<?php\nfunction test($x) { if ($x instanceof Foo) {} }\n";
    let map = parse_and_extract(php);
    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some());
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassReference for instanceof Foo");
    }
}

#[test]
fn docblock_union_type_produces_multiple_references() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @return Foo|Bar\n",
        " */\n",
        "function test() {}\n",
    );
    let map = parse_and_extract(php);

    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some(), "Should find Foo in union return type");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    }

    let bar_offset = php.find("Bar").unwrap() as u32;
    let hit = map.lookup(bar_offset);
    assert!(hit.is_some(), "Should find Bar in union return type");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Bar");
    }
}

#[test]
fn docblock_nullable_type() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @return ?Foo\n",
        " */\n",
        "function test() {}\n",
    );
    let map = parse_and_extract(php);
    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some(), "Should find Foo in nullable return type");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    }
}

#[test]
fn docblock_phpstan_require_extends_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "use Illuminate\\Http\\Resources\\Json\\JsonResource;\n",
        "/** @phpstan-require-extends JsonResource */\n",
        "trait GathersAuthorizations {}\n"
    );
    let map = parse_and_extract(php);
    let docblock_start = php.find("/**").unwrap();
    let name_in_doc = php[docblock_start..].find("JsonResource").unwrap() + docblock_start;

    let hit = map.lookup(name_in_doc as u32);
    assert!(
        hit.is_some(),
        "Should find JsonResource in require-extends docblock"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "JsonResource");
    } else {
        panic!("Expected ClassReference for JsonResource");
    }
}

#[test]
fn docblock_phpstan_require_implements_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "use Countable;\n",
        "/** @phpstan-require-implements Countable */\n",
        "trait GathersAuthorizations {}\n"
    );
    let map = parse_and_extract(php);
    let docblock_start = php.find("/**").unwrap();
    let name_in_doc = php[docblock_start..].find("Countable").unwrap() + docblock_start;

    let hit = map.lookup(name_in_doc as u32);
    assert!(
        hit.is_some(),
        "Should find Countable in require-implements docblock"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Countable");
    } else {
        panic!("Expected ClassReference for Countable");
    }
}

#[test]
fn docblock_phpstan_sealed_produces_class_references() {
    let php = concat!(
        "<?php\n",
        "use App\\FooClass;\n",
        "use App\\BarClass;\n",
        "/** @phpstan-sealed FooClass|BarClass */\n",
        "class BaseClass {}\n"
    );
    let map = parse_and_extract(php);
    let docblock_start = php.find("/**").unwrap();
    let foo_in_doc = php[docblock_start..].find("FooClass").unwrap() + docblock_start;

    let hit = map.lookup(foo_in_doc as u32);
    assert!(
        hit.is_some(),
        "Should find FooClass in @phpstan-sealed docblock"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "FooClass");
    } else {
        panic!("Expected ClassReference for FooClass");
    }

    let bar_in_doc = php[docblock_start..].find("BarClass").unwrap() + docblock_start;
    let hit2 = map.lookup(bar_in_doc as u32);
    assert!(
        hit2.is_some(),
        "Should find BarClass in @phpstan-sealed docblock"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit2.unwrap().kind {
        assert_eq!(name, "BarClass");
    } else {
        panic!("Expected ClassReference for BarClass");
    }
}

#[test]
fn docblock_fqn_type() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @return \\App\\Models\\User\n",
        " */\n",
        "function test() {}\n",
    );
    let map = parse_and_extract(php);
    let user_offset = php.find("\\App\\Models\\User").unwrap() as u32;
    let hit = map.lookup(user_offset);
    assert!(hit.is_some(), "Should find FQN type in docblock");
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "App\\Models\\User");
        assert!(is_fqn, "Docblock FQN type should have is_fqn = true");
    } else {
        panic!("Expected ClassReference, got {:?}", hit.unwrap().kind);
    }
}

#[test]
fn docblock_this_produces_self_static_parent() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    /**\n",
        "     * @return Collection<Item, $this>\n",
        "     */\n",
        "    public function items() {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);
    let this_offset = php.find("$this").unwrap() as u32;
    let hit = map.lookup(this_offset);
    assert!(hit.is_some(), "Should find $this in docblock generic arg");
    if let SymbolKind::SelfStaticParent(kind) = &hit.unwrap().kind {
        assert_eq!(*kind, SelfStaticParentKind::This);
    } else {
        panic!(
            "Expected SelfStaticParent for $this, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn attribute_class_reference() {
    let php = concat!(
        "<?php\n",
        "#[\\Illuminate\\Database\\Eloquent\\Attributes\\CollectedBy(ReviewCollection::class)]\n",
        "class Review {}\n",
    );
    let map = parse_and_extract(php);

    // The attribute class name should be a ClassReference.
    let attr_offset = php
        .find("\\Illuminate\\Database\\Eloquent\\Attributes\\CollectedBy")
        .unwrap() as u32;
    let hit = map.lookup(attr_offset);
    assert!(hit.is_some(), "Should find attribute class reference");
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(
            name,
            "Illuminate\\Database\\Eloquent\\Attributes\\CollectedBy"
        );
        assert!(is_fqn, "Attribute FQN should have is_fqn = true");
    } else {
        panic!(
            "Expected ClassReference for attribute, got {:?}",
            hit.unwrap().kind
        );
    }

    // The argument `ReviewCollection::class` should produce a ClassReference for ReviewCollection.
    let rc_offset = php.find("ReviewCollection").unwrap() as u32;
    let hit = map.lookup(rc_offset);
    assert!(
        hit.is_some(),
        "Should find ReviewCollection in attribute argument"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "ReviewCollection");
    } else {
        panic!(
            "Expected ClassReference for ReviewCollection, got {:?}",
            hit.unwrap().kind
        );
    }

    // The class declaration name `Review` should be ClassDeclaration, not ClassReference.
    let review_offset = php.find("class Review").unwrap() as u32 + 6; // skip "class "
    let hit = map.lookup(review_offset);
    assert!(hit.is_some(), "Should find Review declaration");
    if let SymbolKind::ClassDeclaration { ref name } = hit.unwrap().kind {
        assert_eq!(name, "Review");
    } else {
        panic!(
            "Expected ClassDeclaration for Review, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn fqn_type_hint_in_parameter() {
    let php = "<?php\nfunction test(\\Illuminate\\Support\\Collection $c) {}\n";
    let map = parse_and_extract(php);
    let fqn_offset = php.find("\\Illuminate\\Support\\Collection").unwrap() as u32;
    let hit = map.lookup(fqn_offset);
    assert!(hit.is_some(), "Should find FQN type hint in parameter");
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "Illuminate\\Support\\Collection");
        assert!(is_fqn, "FQN parameter type hint should have is_fqn = true");
    } else {
        panic!(
            "Expected ClassReference for FQN param hint, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn fqn_extends_class_reference() {
    let php = "<?php\nclass Review extends \\Illuminate\\Database\\Eloquent\\Model {}\n";
    let map = parse_and_extract(php);
    let fqn_offset = php.find("\\Illuminate\\Database\\Eloquent\\Model").unwrap() as u32;
    let hit = map.lookup(fqn_offset);
    assert!(hit.is_some(), "Should find FQN in extends clause");
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "Illuminate\\Database\\Eloquent\\Model");
        assert!(is_fqn, "FQN extends should have is_fqn = true");
    } else {
        panic!(
            "Expected ClassReference for FQN extends, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn fqn_lookup_at_middle_of_name() {
    // Verify that the symbol span covers the ENTIRE FQN so that
    // clicking anywhere within it (not just at the leading `\`)
    // resolves correctly.
    let php = concat!(
        "<?php\n",
        "#[\\Illuminate\\Database\\Eloquent\\Attributes\\CollectedBy(ReviewCollection::class)]\n",
        "class Review extends \\Illuminate\\Database\\Eloquent\\Model\n",
        "{\n",
        "    /** @return \\Illuminate\\Database\\Eloquent\\Relations\\HasMany<Review, $this> */\n",
        "    public function replies(): mixed { return $this->hasMany(Review::class); }\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    // ── Attribute FQN: click on "CollectedBy" (last segment) ──
    let cb_offset = php.find("CollectedBy").unwrap() as u32;
    let hit = map.lookup(cb_offset);
    assert!(
        hit.is_some(),
        "Should find attribute FQN when cursor is on 'CollectedBy'"
    );
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(
            name,
            "Illuminate\\Database\\Eloquent\\Attributes\\CollectedBy"
        );
        assert!(is_fqn);
    } else {
        panic!("Expected ClassReference, got {:?}", hit.unwrap().kind);
    }

    // ── Attribute FQN: click on "Database" (middle segment) ──
    // Find the first "Database" which is inside the attribute
    let db_attr_offset = php.find("Database").unwrap() as u32;
    let hit = map.lookup(db_attr_offset);
    assert!(
        hit.is_some(),
        "Should find attribute FQN when cursor is on 'Database'"
    );
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(
            name,
            "Illuminate\\Database\\Eloquent\\Attributes\\CollectedBy"
        );
        assert!(is_fqn);
    } else {
        panic!("Expected ClassReference, got {:?}", hit.unwrap().kind);
    }

    // ── Extends FQN: click on "Model" (last segment) ──
    let model_offset = php.find("Model\n").unwrap() as u32;
    let hit = map.lookup(model_offset);
    assert!(
        hit.is_some(),
        "Should find extends FQN when cursor is on 'Model'"
    );
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "Illuminate\\Database\\Eloquent\\Model");
        assert!(is_fqn);
    } else {
        panic!("Expected ClassReference, got {:?}", hit.unwrap().kind);
    }

    // ── Extends FQN: click on "Eloquent" (middle segment) ──
    // The second "Eloquent" is in the extends clause
    let extends_line_start = php.find("class Review extends").unwrap();
    let eloquent_in_extends =
        php[extends_line_start..].find("Eloquent").unwrap() + extends_line_start;
    let hit = map.lookup(eloquent_in_extends as u32);
    assert!(
        hit.is_some(),
        "Should find extends FQN when cursor is on 'Eloquent'"
    );
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "Illuminate\\Database\\Eloquent\\Model");
        assert!(is_fqn);
    } else {
        panic!("Expected ClassReference, got {:?}", hit.unwrap().kind);
    }

    // ── Docblock FQN: click on "HasMany" (last segment) ──
    let hm_offset = php.find("HasMany").unwrap() as u32;
    let hit = map.lookup(hm_offset);
    assert!(
        hit.is_some(),
        "Should find docblock FQN when cursor is on 'HasMany'"
    );
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "Illuminate\\Database\\Eloquent\\Relations\\HasMany");
        assert!(is_fqn);
    } else {
        panic!("Expected ClassReference, got {:?}", hit.unwrap().kind);
    }

    // ── Docblock FQN: click on "Relations" (middle segment) ──
    let rel_offset = php.find("Relations").unwrap() as u32;
    let hit = map.lookup(rel_offset);
    assert!(
        hit.is_some(),
        "Should find docblock FQN when cursor is on 'Relations'"
    );
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "Illuminate\\Database\\Eloquent\\Relations\\HasMany");
        assert!(is_fqn);
    } else {
        panic!("Expected ClassReference, got {:?}", hit.unwrap().kind);
    }

    // ── Docblock $this inside generic args ──
    let docblock_start = php.find("/** @return").unwrap();
    let this_in_doc = php[docblock_start..].find("$this").unwrap() + docblock_start;
    let hit = map.lookup(this_in_doc as u32);
    assert!(hit.is_some(), "Should find $this in docblock generic arg");
    if let SymbolKind::SelfStaticParent(kind) = &hit.unwrap().kind {
        assert_eq!(*kind, SelfStaticParentKind::This);
    } else {
        panic!(
            "Expected SelfStaticParent for $this, got {:?}",
            hit.unwrap().kind
        );
    }
}

// ── Multi-line docblock tag tests ───────────────────────────────────

/// The name of the class a `ClassReference` span at `offset` points at.
fn class_ref_at(map: &SymbolMap, php: &str, needle: &str) -> String {
    let offset = php.find(needle).unwrap() as u32;
    match map.lookup(offset) {
        Some(SymbolSpan {
            kind: SymbolKind::ClassReference { name, .. },
            ..
        }) => name.to_string(),
        other => panic!("expected a ClassReference at {needle:?}, got {other:?}"),
    }
}

/// The name of a `MemberDeclaration` span at the first occurrence of `needle`.
fn member_decl_at(map: &SymbolMap, php: &str, needle: &str) -> String {
    let offset = php.find(needle).unwrap() as u32;
    match map.lookup(offset) {
        Some(SymbolSpan {
            kind: SymbolKind::MemberDeclaration { name, .. },
            ..
        }) => name.to_string(),
        other => panic!("expected a MemberDeclaration at {needle:?}, got {other:?}"),
    }
}

#[test]
fn multiline_method_tag_produces_spans_for_every_part() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @method Collection<\n",
        " *     int,\n",
        " *     Item\n",
        " * > fetchAll(Filter $filter)\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    assert_eq!(class_ref_at(&map, php, "Collection"), "Collection");
    assert_eq!(class_ref_at(&map, php, "Item"), "Item");
    assert_eq!(member_decl_at(&map, php, "fetchAll"), "fetchAll");
    assert_eq!(class_ref_at(&map, php, "Filter"), "Filter");
}

#[test]
fn multiline_property_tag_produces_spans_for_every_part() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @property Wrapper<\n",
        " *     Payload\n",
        " * > $payload\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    assert_eq!(class_ref_at(&map, php, "Wrapper"), "Wrapper");
    assert_eq!(class_ref_at(&map, php, "Payload"), "Payload");
    assert_eq!(member_decl_at(&map, php, "payload\n"), "payload");
}

#[test]
fn multiline_array_shape_return_resolves_nested_classes() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @return array{\n",
        " *     first: Alpha,\n",
        " *     second: \\App\\Beta,\n",
        " * }\n",
        " */\n",
        "function f() {}\n",
    );
    let map = parse_and_extract(php);

    assert_eq!(class_ref_at(&map, php, "Alpha"), "Alpha");
    assert_eq!(class_ref_at(&map, php, "\\App\\Beta"), "App\\Beta");
}

#[test]
fn static_method_tag_with_parenthesised_return_type() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @method static (string|int)[] getArray()\n",
        " * @method static Wrapped getWrapped()\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("getArray").unwrap() as u32;
    match map.lookup(offset) {
        Some(SymbolSpan {
            kind:
                SymbolKind::MemberDeclaration {
                    name,
                    is_static,
                    is_method,
                },
            ..
        }) => {
            assert_eq!(name, "getArray");
            assert!(is_method, "an `@method` tag declares a method");
            assert!(is_static, "the `static` modifier must be recorded");
        }
        other => panic!("expected a static MemberDeclaration, got {other:?}"),
    }

    assert_eq!(member_decl_at(&map, php, "getWrapped"), "getWrapped");
    assert_eq!(class_ref_at(&map, php, "Wrapped"), "Wrapped");
}

#[test]
fn method_tag_inline_template_is_registered_as_template_def() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @method TVal get<TVal of mixed>(TVal $default)\n",
        " */\n",
        "class Box {}\n",
    );
    let map = parse_and_extract(php);

    let return_offset = php.find("TVal get").unwrap() as u32;
    assert!(
        map.find_template_def("TVal", return_offset).is_some(),
        "TVal in the return type should resolve to the tag's own inline template"
    );

    let param_offset = php.find("TVal $default").unwrap() as u32;
    assert!(
        map.find_template_def("TVal", param_offset).is_some(),
        "TVal in the parameter type should resolve to the tag's own inline template"
    );
}

#[test]
fn method_tag_inline_template_does_not_leak_into_other_method_tags() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @method TVal get<TVal of mixed>(TVal $default)\n",
        " * @method void set(TVal $value)\n",
        " */\n",
        "class Box {}\n",
    );
    let map = parse_and_extract(php);

    let leaked_offset = php.find("TVal $value").unwrap() as u32;
    assert!(
        map.find_template_def("TVal", leaked_offset).is_none(),
        "an inline template from one @method tag must not scope into another"
    );
}

// ── @template tag tests ─────────────────────────────────────────────

#[test]
fn template_tag_bound_type_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @template-covariant TNode of AstNode\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);
    let ast_offset = php.find("AstNode").unwrap() as u32;
    let hit = map.lookup(ast_offset);
    assert!(
        hit.is_some(),
        "Should find bound type AstNode in @template tag"
    );
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "AstNode");
        assert!(!is_fqn);
    } else {
        panic!(
            "Expected ClassReference for AstNode, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn template_tag_without_bound_produces_no_span() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @template T\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);
    // "T" should NOT produce a ClassReference — it's a parameter name.
    let t_offset = php.find(" T\n").unwrap() as u32 + 1; // offset of 'T'
    let hit = map.lookup(t_offset);
    assert!(
        hit.is_none(),
        "Template parameter name should not be navigable"
    );
}

#[test]
fn template_tag_fqn_bound() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @template T of \\App\\Contracts\\Renderable\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);
    let r_offset = php.find("\\App\\Contracts\\Renderable").unwrap() as u32;
    let hit = map.lookup(r_offset);
    assert!(hit.is_some(), "Should find FQN bound type");
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "App\\Contracts\\Renderable");
        assert!(is_fqn);
    } else {
        panic!("Expected ClassReference, got {:?}", hit.unwrap().kind);
    }
}

#[test]
fn template_covariant_and_contravariant_tags() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @template-covariant TOut of Output\n",
        " * @template-contravariant TIn of Input\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let out_offset = php.find("Output").unwrap() as u32;
    let hit = map.lookup(out_offset);
    assert!(hit.is_some(), "Should find Output bound");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Output");
    } else {
        panic!("Expected ClassReference for Output");
    }

    let in_offset = php.find("Input").unwrap() as u32;
    let hit = map.lookup(in_offset);
    assert!(hit.is_some(), "Should find Input bound");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Input");
    } else {
        panic!("Expected ClassReference for Input");
    }
}

#[test]
fn phpstan_template_tag() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @phpstan-template T of Collection\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);
    let c_offset = php.find("Collection").unwrap() as u32;
    let hit = map.lookup(c_offset);
    assert!(
        hit.is_some(),
        "Should find Collection bound from @phpstan-template"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Collection");
    } else {
        panic!("Expected ClassReference for Collection");
    }
}

// ── VarDefSite extraction tests ─────────────────────────────────────

#[test]
fn callable_param_type_spans_are_tight() {
    // Verify that TKey inside `callable(TValue, TKey): mixed` gets a
    // ClassReference span that covers exactly `TKey`, not `TKey): mixed …`.
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @template TKey of array-key\n",
        " * @template TValue\n",
        " */\n",
        "class Col {\n",
        "    /**\n",
        "     * @param callable(TValue, TKey): mixed $callback\n",
        "     * @return static\n",
        "     */\n",
        "    public function each(callable $callback): static { return $this; }\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    // Find the byte offset of `TKey` inside the @param callable line.
    let param_line = php.find("@param callable(TValue, TKey): mixed").unwrap();
    let tkey_offset = php[param_line..].find("TKey").unwrap() + param_line;

    // There should be a ClassReference span starting exactly at tkey_offset.
    let span = map
        .spans
        .iter()
        .find(|s| s.start == tkey_offset as u32)
        .unwrap_or_else(|| {
            panic!(
                "Should find a span starting at TKey offset {}; spans: {:?}",
                tkey_offset,
                map.spans
                    .iter()
                    .filter(|s| {
                        matches!(
                            &s.kind,
                            SymbolKind::ClassReference { name, .. } if name == "TKey" || name == "TValue"
                        )
                    })
                    .collect::<Vec<_>>()
            )
        });

    assert_eq!(
        span.end - span.start,
        4,
        "TKey span should be exactly 4 bytes wide, but was {} ({}..{}), covering {:?}",
        span.end - span.start,
        span.start,
        span.end,
        &php[span.start as usize..span.end as usize],
    );

    assert!(
        matches!(&span.kind, SymbolKind::ClassReference { name, .. } if name == "TKey"),
        "span at TKey offset should be a ClassReference for TKey, got {:?}",
        span.kind,
    );
}

// ── $this as SelfStaticParent tests ─────────────────────────────────

#[test]
fn this_variable_emits_self_static_parent() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    public function bar(): void {\n",
        "        $this->baz();\n",
        "    }\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    // Find the $this token (not the one inside ->baz subject_text)
    let this_offset = php.find("$this->baz").unwrap() as u32;
    let hit = map.lookup(this_offset);
    assert!(hit.is_some(), "Should find a span at $this");
    match &hit.unwrap().kind {
        SymbolKind::SelfStaticParent(kind) => {
            assert_eq!(
                *kind,
                SelfStaticParentKind::This,
                "$this should map to This variant"
            );
        }
        other => panic!("Expected SelfStaticParent for $this, got {:?}", other),
    }
}

#[test]
fn this_variable_standalone_emits_self_static_parent() {
    // `$this` on its own (not as part of ->)
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    public function bar(): self {\n",
        "        return $this;\n",
        "    }\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let this_offset = php.find("$this;").unwrap() as u32;
    let hit = map.lookup(this_offset);
    assert!(hit.is_some(), "Should find a span at standalone $this");
    match &hit.unwrap().kind {
        SymbolKind::SelfStaticParent(kind) => {
            assert_eq!(*kind, SelfStaticParentKind::This);
        }
        other => panic!(
            "Expected SelfStaticParent for standalone $this, got {:?}",
            other
        ),
    }
}

#[test]
fn regular_variable_still_emits_variable() {
    let php = "<?php\nfunction f() { $x = 1; }\n";
    let map = parse_and_extract(php);

    let x_offset = php.find("$x").unwrap() as u32;
    let hit = map.lookup(x_offset);
    assert!(hit.is_some());
    match &hit.unwrap().kind {
        SymbolKind::Variable { name } => {
            assert_eq!(name, "x", "$x should still emit Variable");
        }
        other => panic!("Expected Variable for $x, got {:?}", other),
    }
}

// ── Array suffix stripping tests ────────────────────────────────────

#[test]
fn docblock_array_suffix_type_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "class AstNode {}\n",
        "class Foo {\n",
        "    /** @return AstNode[] */\n",
        "    public function getChildren(): array { return []; }\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    // Find the AstNode in the @return tag (not the class declaration)
    let docblock_start = php.find("/** @return").unwrap();
    let ast_in_doc = php[docblock_start..].find("AstNode").unwrap() + docblock_start;
    let hit = map.lookup(ast_in_doc as u32);
    assert!(hit.is_some(), "Should find AstNode in @return AstNode[]");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(
            name, "AstNode",
            "Name should be 'AstNode' without [] suffix"
        );
    } else {
        panic!(
            "Expected ClassReference for AstNode[], got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn docblock_array_suffix_span_excludes_brackets() {
    let php = concat!(
        "<?php\n",
        "class Item {}\n",
        "class Holder {\n",
        "    /** @var Item[] */\n",
        "    public array $items = [];\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let docblock_start = php.find("/** @var").unwrap();
    let item_in_doc = php[docblock_start..].find("Item").unwrap() + docblock_start;
    let hit = map.lookup(item_in_doc as u32);
    assert!(hit.is_some(), "Should find Item in @var Item[]");
    let span = hit.unwrap();
    let span_text = &php[span.start as usize..span.end as usize];
    assert_eq!(
        span_text, "Item",
        "Span should cover 'Item' only, not 'Item[]'"
    );
}

#[test]
fn benevolent_wrapper_is_not_a_class_reference() {
    // PHPStan's `__benevolent<T>` wrapper is a pseudo-type: the wrapper
    // itself must not produce a ClassReference span (which would feed
    // the unknown-class diagnostic), but the inner type still does.
    let php = concat!(
        "<?php\n",
        "class Loop {}\n",
        "class Holder {\n",
        "    /** @var __benevolent<Loop|null> */\n",
        "    public $loop;\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let docblock_start = php.find("/** @var").unwrap();
    let benevolent_in_doc = php[docblock_start..].find("__benevolent").unwrap() + docblock_start;
    let hit = map.lookup(benevolent_in_doc as u32);
    assert!(
        !matches!(
            hit.map(|s| &s.kind),
            Some(SymbolKind::ClassReference { .. })
        ),
        "__benevolent must not be a ClassReference, got {:?}",
        hit.map(|s| &s.kind)
    );

    let loop_in_doc = php[docblock_start..].find("Loop").unwrap() + docblock_start;
    let hit = map.lookup(loop_in_doc as u32);
    match hit.map(|s| &s.kind) {
        Some(SymbolKind::ClassReference { name, .. }) => assert_eq!(name, "Loop"),
        other => panic!("Expected ClassReference for Loop, got {:?}", other),
    }
}

#[test]
fn recursive_type_and_its_self_reference_are_not_class_references() {
    let php = concat!(
        "<?php\n",
        "class Leaf {}\n",
        "class Holder {\n",
        "    /** @var __recursive<array<string, Leaf|__recursion>> */\n",
        "    public $tree;\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let docblock_start = php.find("/** @var").unwrap();
    for pseudo in ["__recursive", "__recursion"] {
        let offset = php[docblock_start..].find(pseudo).unwrap() + docblock_start;
        let hit = map.lookup(offset as u32);
        assert!(
            !matches!(
                hit.map(|s| &s.kind),
                Some(SymbolKind::ClassReference { .. })
            ),
            "{pseudo} must not be a ClassReference, got {:?}",
            hit.map(|s| &s.kind)
        );
    }

    let leaf_in_doc = php[docblock_start..].find("Leaf").unwrap() + docblock_start;
    match map.lookup(leaf_in_doc as u32).map(|s| &s.kind) {
        Some(SymbolKind::ClassReference { name, .. }) => assert_eq!(name, "Leaf"),
        other => panic!("Expected ClassReference for Leaf, got {:?}", other),
    }
}

// ── Conditional return type tests ───────────────────────────────────

#[test]
fn conditional_return_type_all_parts_get_spans() {
    // PHPStan conditional return type:
    //   ($abstract is class-string<TClass> ? TClass : Container)
    // All three type positions (class-string<TClass>, TClass, Container)
    // should produce ClassReference spans.
    let php = concat!(
        "<?php\n",
        "class Container {\n",
        "    /**\n",
        "     * @template TClass\n",
        "     * @param string|null $abstract\n",
        "     * @return ($abstract is class-string<TClass> ? TClass : Container)\n",
        "     */\n",
        "    public function make($abstract) {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    // Find offsets of each TClass and Container in the @return line.
    let return_line_start = php.find("@return").unwrap();

    // First TClass — inside class-string<TClass>
    let first_tclass_offset = php[return_line_start..].find("TClass").unwrap() + return_line_start;
    let hit1 = map.lookup(first_tclass_offset as u32);
    assert!(
        hit1.is_some(),
        "Should find first TClass (inside class-string<TClass>)"
    );
    let span1 = hit1.unwrap();
    assert_eq!(&php[span1.start as usize..span1.end as usize], "TClass");

    // Second TClass — the true branch of the conditional
    let after_first = first_tclass_offset + "TClass".len();
    let second_tclass_offset = php[after_first..].find("TClass").unwrap() + after_first;
    let hit2 = map.lookup(second_tclass_offset as u32);
    assert!(
        hit2.is_some(),
        "Should find second TClass (true branch of conditional)"
    );
    let span2 = hit2.unwrap();
    assert_eq!(&php[span2.start as usize..span2.end as usize], "TClass");
    assert_ne!(
        span1.start, span2.start,
        "The two TClass spans should be at different offsets"
    );

    // Container — the false branch of the conditional
    let container_in_return =
        php[return_line_start..].find("Container").unwrap() + return_line_start;
    let hit3 = map.lookup(container_in_return as u32);
    assert!(
        hit3.is_some(),
        "Should find Container (false branch of conditional)"
    );
    let span3 = hit3.unwrap();
    assert_eq!(&php[span3.start as usize..span3.end as usize], "Container");
}

#[test]
fn conditional_return_type_with_not_keyword() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    /**\n",
        "     * @return ($x is not null ? Foo : Bar)\n",
        "     */\n",
        "    public function test($x) {}\n",
        "}\n",
        "class Bar {}\n",
    );
    let map = parse_and_extract(php);

    let return_start = php.find("@return").unwrap();
    let foo_in_return = php[return_start..].find("Foo").unwrap() + return_start;
    let bar_in_return = php[return_start..].find("Bar").unwrap() + return_start;

    let hit_foo = map.lookup(foo_in_return as u32);
    assert!(
        hit_foo.is_some(),
        "Should find Foo in true branch of conditional with 'is not'"
    );

    let hit_bar = map.lookup(bar_in_return as u32);
    assert!(
        hit_bar.is_some(),
        "Should find Bar in false branch of conditional with 'is not'"
    );
}

#[test]
fn docblock_callable_return_type_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "class Pencil {}\n",
        "class Factory {\n",
        "    /** @var \\Closure(): Pencil $supplier */\n",
        "    private $supplier;\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    // The return type `Pencil` of `\Closure(): Pencil` should be a
    // navigable ClassReference, not swallowed into the Closure span.
    let docblock_start = php.find("/** @var").unwrap();
    let pencil_in_doc = php[docblock_start..].find("Pencil").unwrap() + docblock_start;
    let hit = map.lookup(pencil_in_doc as u32);
    assert!(hit.is_some(), "Should find Pencil in callable return type");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Pencil");
    } else {
        panic!(
            "Expected ClassReference for Pencil, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn docblock_callable_param_types_produce_class_references() {
    let php = concat!(
        "<?php\n",
        "class Request {}\n",
        "class Response {}\n",
        "class Handler {\n",
        "    /** @var callable(Request): Response $handler */\n",
        "    private $handler;\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let docblock_start = php.find("/** @var").unwrap();

    // Parameter type `Request` should be navigable.
    let request_in_doc = php[docblock_start..].find("Request").unwrap() + docblock_start;
    let hit = map.lookup(request_in_doc as u32);
    assert!(hit.is_some(), "Should find Request in callable param type");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Request");
    } else {
        panic!(
            "Expected ClassReference for Request, got {:?}",
            hit.unwrap().kind
        );
    }

    // Return type `Response` should be navigable.
    let response_in_doc = php[docblock_start..].find("Response").unwrap() + docblock_start;
    let hit = map.lookup(response_in_doc as u32);
    assert!(
        hit.is_some(),
        "Should find Response in callable return type"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Response");
    } else {
        panic!(
            "Expected ClassReference for Response, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn docblock_closure_fqn_callable_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "class Result {}\n",
        "class Worker {\n",
        "    /** @param \\Closure(int): Result $cb */\n",
        "    public function run($cb) {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let docblock_start = php.find("/** @param").unwrap();

    // `\Closure` should be a navigable ClassReference with is_fqn=true.
    let closure_in_doc = php[docblock_start..].find("\\Closure").unwrap() + docblock_start;
    let hit = map.lookup(closure_in_doc as u32);
    assert!(hit.is_some(), "Should find \\Closure as a ClassReference");
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "Closure");
        assert!(is_fqn, "\\Closure should be FQN");
    } else {
        panic!("Expected ClassReference for Closure");
    }

    // `Result` should also be navigable.
    let result_in_doc = php[docblock_start..].find("Result").unwrap() + docblock_start;
    let hit = map.lookup(result_in_doc as u32);
    assert!(hit.is_some(), "Should find Result in callable return type");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Result");
    } else {
        panic!("Expected ClassReference for Result");
    }
}

#[test]
fn template_param_in_use_tag_generic_arg() {
    // `TModel` inside `@use Foo<TModel>` should produce a ClassReference span,
    // and the template def scope should cover it so hover can resolve it.
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @template TModel of \\stdClass\n",
        " */\n",
        "class Builder {\n",
        "    /** @use SomeTrait<TModel> */\n",
        "    use SomeTrait;\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    // TModel inside the generic arg should be in the symbol map.
    let use_line_offset = php.find("@use").unwrap();
    let tmodel_in_use = php[use_line_offset..].find("TModel").unwrap() + use_line_offset;
    let hit = map.lookup(tmodel_in_use as u32);
    assert!(
        hit.is_some(),
        "Should find TModel in @use generic arg in symbol map"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "TModel");
    } else {
        panic!(
            "Expected ClassReference for TModel, got {:?}",
            hit.unwrap().kind
        );
    }

    // The template def scope should cover the TModel usage.
    let found = map.find_template_def("TModel", tmodel_in_use as u32);
    assert!(
        found.is_some(),
        "Template def for TModel should cover the @use line"
    );
}

#[test]
fn static_keyword_in_generic_arg_produces_span() {
    // `static` inside `@return Builder<static>` should produce a
    // SelfStaticParent span so that hover works.
    let php = concat!(
        "<?php\n",
        "class Model {\n",
        "    /** @return Builder<static> */\n",
        "    public static function query() {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let return_line_offset = php.find("@return").unwrap();
    let static_in_generic = php[return_line_offset..].find("static").unwrap() + return_line_offset;
    let hit = map.lookup(static_in_generic as u32);
    assert!(
        hit.is_some(),
        "Should find `static` in generic arg in symbol map"
    );
    match &hit.unwrap().kind {
        SymbolKind::SelfStaticParent(kind) => {
            assert_eq!(*kind, SelfStaticParentKind::Static);
        }
        SymbolKind::ClassReference { name, .. } => {
            // `static` is in NON_NAVIGABLE, so it should NOT be a ClassReference.
            panic!(
                "static should be SelfStaticParent, not ClassReference({})",
                name
            );
        }
        other => {
            panic!("Expected SelfStaticParent for static, got {:?}", other);
        }
    }
}

#[test]
fn docblock_parenthesized_callable_in_union_produces_class_reference() {
    // `(\Closure(static): mixed)|string|array` — the outer parens are
    // grouping parens, not a conditional type.  `\Closure` inside should
    // still be recognised as a navigable ClassReference.
    let php = concat!(
        "<?php\n",
        "class Builder {\n",
        "    /**\n",
        "     * @param  (\\Closure(static): mixed)|string|array  $column\n",
        "     * @return $this\n",
        "     */\n",
        "    public function where($column) {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let docblock_start = php.find("/**").unwrap();

    // `\Closure` inside the parenthesized callable should be a ClassReference.
    let closure_in_doc = php[docblock_start..].find("\\Closure").unwrap() + docblock_start;
    let hit = map.lookup(closure_in_doc as u32);
    assert!(
        hit.is_some(),
        "Should find \\Closure inside parenthesized callable as ClassReference"
    );
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "Closure");
        assert!(is_fqn, "\\Closure should be FQN");
        // The span should cover exactly `\Closure`, not `(\Closure`.
        let span = hit.unwrap();
        let span_text = &php[span.start as usize..span.end as usize];
        assert_eq!(span_text, "\\Closure", "Span should cover only \\Closure");
    } else {
        panic!(
            "Expected ClassReference for \\Closure, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn class_const_class_in_property_default_produces_class_reference() {
    // `Foo::class` inside a property default value should produce a
    // ClassReference span for `Foo`.
    let php = concat!(
        "<?php\n",
        "class Foo {}\n",
        "class Bar {\n",
        "    protected $casts = [\n",
        "        'icing' => Foo::class,\n",
        "    ];\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let foo_in_casts = php.find("Foo::class").unwrap();
    let hit = map.lookup(foo_in_casts as u32);
    assert!(
        hit.is_some(),
        "Should find Foo in Foo::class as a ClassReference"
    );
    if let SymbolKind::ClassReference { name, .. } = &hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!(
            "Expected ClassReference for Foo, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn multiline_docblock_generic_arg_produces_class_reference() {
    // A class name inside a multiline `@return` generic type should
    // produce a ClassReference span.  Template parameters used inside
    // the multiline type should also be navigable.
    let php = concat!(
        "<?php\n",
        "class SomeCollection {}\n",
        "/**\n",
        " * @template TValue\n",
        " */\n",
        "class Demo {\n",
        "    /**\n",
        "     * @return array<\n",
        "     *   string,\n",
        "     *   SomeCollection<int, TValue>\n",
        "     * >\n",
        "     */\n",
        "    public function grouped() {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let doc_start = php.find("     * @return").unwrap();
    let some_coll = php[doc_start..].find("SomeCollection").unwrap() + doc_start;
    let hit = map.lookup(some_coll as u32);
    assert!(
        hit.is_some(),
        "Should find SomeCollection in multiline @return generic arg"
    );
    let span = hit.unwrap();
    if let SymbolKind::ClassReference { name, .. } = &span.kind {
        assert_eq!(name, "SomeCollection");
        // Verify the span text matches the original source exactly.
        let span_text = &php[span.start as usize..span.end as usize];
        assert_eq!(
            span_text, "SomeCollection",
            "Span text should be exactly 'SomeCollection', got {:?}",
            span_text
        );
    } else {
        panic!(
            "Expected ClassReference for SomeCollection, got {:?}",
            span.kind
        );
    }

    // TValue inside the multiline generic arg should also be navigable.
    let tvalue_pos = php[doc_start..].find("TValue").unwrap() + doc_start;
    let hit2 = map.lookup(tvalue_pos as u32);
    assert!(
        hit2.is_some(),
        "Should find TValue in multiline @return generic arg"
    );
    let span2 = hit2.unwrap();
    if let SymbolKind::ClassReference { name, .. } = &span2.kind {
        assert_eq!(name, "TValue");
        let span_text = &php[span2.start as usize..span2.end as usize];
        assert_eq!(
            span_text, "TValue",
            "Span text should be exactly 'TValue', got {:?}",
            span_text
        );
    } else {
        panic!("Expected ClassReference for TValue, got {:?}", span2.kind);
    }

    // The template def scope should cover the TValue usage.
    let found = map.find_template_def("TValue", tvalue_pos as u32);
    assert!(
        found.is_some(),
        "Template def for TValue should cover the multiline @return usage"
    );
}

#[test]
fn phpstan_assert_tag_produces_class_reference() {
    // `@phpstan-assert-if-false Rock $value` should produce a
    // ClassReference span for `Rock`.
    let php = concat!(
        "<?php\n",
        "class Rock {}\n",
        "class Checker {\n",
        "    /** @phpstan-assert-if-false Rock $value */\n",
        "    public function isValid($value): bool { return true; }\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let doc_start = php.find("@phpstan-assert-if-false").unwrap();
    let rock_pos = php[doc_start..].find("Rock").unwrap() + doc_start;
    let hit = map.lookup(rock_pos as u32);
    assert!(
        hit.is_some(),
        "Should find Rock in @phpstan-assert-if-false as a ClassReference"
    );
    let span = hit.unwrap();
    if let SymbolKind::ClassReference { name, .. } = &span.kind {
        assert_eq!(name, "Rock");
        let span_text = &php[span.start as usize..span.end as usize];
        assert_eq!(span_text, "Rock");
    } else {
        panic!("Expected ClassReference for Rock, got {:?}", span.kind);
    }
}

// ── Top-level const statement ───────────────────────────────────────────────

#[test]
fn top_level_const_value_produces_class_reference() {
    let php = "<?php\nconst MY_CLASS = Foo::class;\n";
    let map = parse_and_extract(php);
    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some(), "Should find Foo in const value expression");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!(
            "Expected ClassReference for Foo, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn top_level_const_multiple_items() {
    let php = "<?php\nconst A = Foo::class, B = Bar::class;\n";
    let map = parse_and_extract(php);

    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit_foo = map.lookup(foo_offset);
    assert!(hit_foo.is_some(), "Should find Foo in first const item");
    if let SymbolKind::ClassReference { ref name, .. } = hit_foo.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassReference for Foo");
    }

    let bar_offset = php.find("Bar").unwrap() as u32;
    let hit_bar = map.lookup(bar_offset);
    assert!(hit_bar.is_some(), "Should find Bar in second const item");
    if let SymbolKind::ClassReference { ref name, .. } = hit_bar.unwrap().kind {
        assert_eq!(name, "Bar");
    } else {
        panic!("Expected ClassReference for Bar");
    }
}

// ── Anonymous class ─────────────────────────────────────────────────────────

#[test]
fn anonymous_class_extends_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "function test() {\n",
        "    return new class extends Foo implements Bar {};\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some(), "Should find Foo in anonymous class extends");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassReference for Foo");
    }

    let bar_offset = php.find("Bar").unwrap() as u32;
    let hit2 = map.lookup(bar_offset);
    assert!(
        hit2.is_some(),
        "Should find Bar in anonymous class implements"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit2.unwrap().kind {
        assert_eq!(name, "Bar");
    } else {
        panic!("Expected ClassReference for Bar");
    }
}

#[test]
fn anonymous_class_members_are_extracted() {
    let php = concat!(
        "<?php\n",
        "function test() {\n",
        "    return new class {\n",
        "        public function run(Baz $b) {}\n",
        "    };\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let baz_offset = php.find("Baz").unwrap() as u32;
    let hit = map.lookup(baz_offset);
    assert!(
        hit.is_some(),
        "Should find Baz in anonymous class method param type"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Baz");
    } else {
        panic!("Expected ClassReference for Baz");
    }
}

#[test]
fn anonymous_class_constructor_args_are_extracted() {
    let php = concat!(
        "<?php\n",
        "function test() {\n",
        "    return new class(new Qux()) {};\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let qux_offset = php.find("Qux").unwrap() as u32;
    let hit = map.lookup(qux_offset);
    assert!(
        hit.is_some(),
        "Should find Qux in anonymous class constructor arg"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Qux");
    } else {
        panic!("Expected ClassReference for Qux");
    }
}

// ── Language constructs ─────────────────────────────────────────────────────

#[test]
fn construct_isset_extracts_inner_expressions() {
    let php = "<?php\nfunction t() { isset($foo->bar); }\n";
    let map = parse_and_extract(php);

    let bar_offset = php.find("bar").unwrap() as u32;
    let hit = map.lookup(bar_offset);
    assert!(hit.is_some(), "Should find bar in isset()");
    if let SymbolKind::MemberAccess {
        ref member_name, ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "bar");
    } else {
        panic!("Expected MemberAccess for bar, got {:?}", hit.unwrap().kind);
    }
}

#[test]
fn construct_empty_extracts_inner_expression() {
    let php = "<?php\nfunction t() { empty($foo->name); }\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("name").unwrap() as u32;
    let hit = map.lookup(name_offset);
    assert!(hit.is_some(), "Should find name in empty()");
    if let SymbolKind::MemberAccess {
        ref member_name, ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "name");
    } else {
        panic!(
            "Expected MemberAccess for name, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn construct_print_extracts_inner_expression() {
    let php = "<?php\nfunction t(Foo $x) { print $x->label; }\n";
    let map = parse_and_extract(php);

    let label_offset = php.find("label").unwrap() as u32;
    let hit = map.lookup(label_offset);
    assert!(hit.is_some(), "Should find label in print expression");
    if let SymbolKind::MemberAccess {
        ref member_name, ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "label");
    } else {
        panic!("Expected MemberAccess for label");
    }
}

// ── Composite strings (interpolation) ───────────────────────────────────────

#[test]
fn composite_string_extracts_variable() {
    let php = "<?php\nfunction t() { $x = 1; echo \"val={$x}\"; }\n";
    let map = parse_and_extract(php);

    // The $x inside the interpolated string should have a Variable span.
    // Find the second occurrence of $x (the one inside the string).
    let first_x = php.find("$x").unwrap();
    let second_x = php[first_x + 2..].find("$x").unwrap() + first_x + 2;
    let hit = map.lookup(second_x as u32);
    assert!(hit.is_some(), "Should find $x inside interpolated string");
    if let SymbolKind::Variable { ref name } = hit.unwrap().kind {
        assert_eq!(name, "x");
    } else {
        panic!("Expected Variable for $x, got {:?}", hit.unwrap().kind);
    }
}

#[test]
fn composite_string_braced_expression_extracts_member_access() {
    let php = "<?php\nfunction t() { echo \"name={$obj->name}\"; }\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("name}").unwrap() as u32;
    let hit = map.lookup(name_offset);
    assert!(
        hit.is_some(),
        "Should find member access inside braced string expression"
    );
    if let SymbolKind::MemberAccess {
        ref member_name, ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "name");
    } else {
        panic!(
            "Expected MemberAccess for name, got {:?}",
            hit.unwrap().kind
        );
    }
}

// ── Array append ────────────────────────────────────────────────────────────

#[test]
fn array_append_extracts_array_variable() {
    let php = "<?php\nfunction t() { $arr[] = 1; }\n";
    let map = parse_and_extract(php);

    let arr_offset = php.find("$arr").unwrap() as u32;
    let hit = map.lookup(arr_offset);
    assert!(hit.is_some(), "Should find $arr in array append LHS");
    if let SymbolKind::Variable { ref name } = hit.unwrap().kind {
        assert_eq!(name, "arr");
    } else {
        panic!("Expected Variable for $arr, got {:?}", hit.unwrap().kind);
    }
}

// ── Standalone constant access ──────────────────────────────────────────────

#[test]
fn constant_access_produces_constant_reference() {
    let php = "<?php\nfunction t() { echo PHP_EOL; }\n";
    let map = parse_and_extract(php);

    let eol_offset = php.find("PHP_EOL").unwrap() as u32;
    let hit = map.lookup(eol_offset);
    assert!(hit.is_some(), "Should find PHP_EOL as ConstantReference");
    if let SymbolKind::ConstantReference {
        ref name,
        is_definition,
    } = hit.unwrap().kind
    {
        assert_eq!(name, "PHP_EOL");
        assert!(!is_definition);
    } else {
        panic!(
            "Expected ConstantReference for PHP_EOL, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn static_class_constant_access_produces_class_reference() {
    // `\App\MyClass::FOO` — the class part should be a ClassReference.
    let php = "<?php\nfunction t() { echo \\App\\MyClass::FOO; }\n";
    let map = parse_and_extract(php);

    let class_offset = php.find("\\App\\MyClass").unwrap() as u32;
    let hit = map.lookup(class_offset);
    assert!(hit.is_some(), "Should find \\App\\MyClass");
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "App\\MyClass");
        assert!(is_fqn);
    } else {
        panic!(
            "Expected ClassReference for App\\MyClass, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn namespaced_standalone_constant_produces_constant_reference() {
    // A standalone namespaced constant like `PHPStan\PHP_VERSION_ID` is a
    // ConstantAccess in the parser — it must NOT be emitted as a
    // ClassReference, which would cause false "unknown class" diagnostics.
    let php = "<?php\nfunction t() { echo \\PHPStan\\PHP_VERSION_ID; }\n";
    let map = parse_and_extract(php);

    let const_offset = php.find("\\PHPStan\\PHP_VERSION_ID").unwrap() as u32;
    let hit = map.lookup(const_offset);
    assert!(
        hit.is_some(),
        "Should find \\PHPStan\\PHP_VERSION_ID as ConstantReference"
    );
    if let SymbolKind::ConstantReference {
        ref name,
        is_definition,
    } = hit.unwrap().kind
    {
        assert_eq!(name, "PHPStan\\PHP_VERSION_ID");
        assert!(!is_definition);
    } else {
        panic!(
            "Expected ConstantReference for PHPStan\\PHP_VERSION_ID, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn define_call_names_the_constant_it_declares() {
    let php = "<?php\ndefine('FOO', 1);\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("FOO").unwrap() as u32;
    let hit = map.lookup(name_offset).expect("define() names a constant");
    assert!(
        matches!(
            hit.kind,
            SymbolKind::ConstantReference {
                ref name,
                is_definition: true,
            } if name == "FOO"
        ),
        "Expected the declaration of FOO, got {:?}",
        hit.kind
    );
    assert_eq!(
        (hit.start, hit.end),
        (name_offset, name_offset + 3),
        "the span covers the name alone so a rename edit leaves the quotes"
    );
}

#[test]
fn define_call_with_a_namespaced_name_keeps_the_namespace() {
    let php = "<?php\ndefine('App\\FOO', 1);\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("App").unwrap() as u32;
    let hit = map
        .lookup(name_offset)
        .expect("a namespaced define() names a constant");
    assert!(
        matches!(
            hit.kind,
            SymbolKind::ConstantReference { ref name, .. } if name == "App\\FOO"
        ),
        "Expected the declaration of App\\FOO, got {:?}",
        hit.kind
    );
}

#[test]
fn define_call_whose_name_needs_unescaping_declares_nothing() {
    // The span is what a rename rewrites, so it may only cover a name the
    // source spells literally.  `"FO\x4F"` reaches PHP as `FOO` but reads
    // as something else, and rewriting it would corrupt the call.
    let php = "<?php\ndefine(\"FO\\x4F\", 1);\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("FO\\x4F").unwrap() as u32;
    assert!(
        map.lookup(name_offset).is_none(),
        "An escaped name should declare nothing, got {:?}",
        map.lookup(name_offset).map(|hit| &hit.kind)
    );
}

#[test]
fn define_call_with_a_non_literal_name_declares_nothing() {
    // `define($name, 1)` names no constant the extractor can see, and a
    // span over `$name` would make rename rewrite a variable.
    let php = "<?php\nfunction t(string $name) { define($name, 1); }\n";
    let map = parse_and_extract(php);

    let name_offset = php.rfind("$name").unwrap() as u32;
    let hit = map.lookup(name_offset).expect("the variable is navigable");
    assert!(
        matches!(hit.kind, SymbolKind::Variable { .. }),
        "Expected a variable, got {:?}",
        hit.kind
    );
}

#[test]
fn define_call_with_an_escaped_backslash_keeps_the_namespace() {
    // The doubled backslash is a single-quoted string escape for `\`, so
    // the constant this defines is the namespaced `App\FOO`, not the
    // literal text `App\\FOO`.
    let php = "<?php\ndefine('App\\\\FOO', 1);\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("App").unwrap() as u32;
    let hit = map
        .lookup(name_offset)
        .expect("an escaped namespaced define() names a constant");
    assert!(
        matches!(
            hit.kind,
            SymbolKind::ConstantReference { ref name, is_definition: true } if name == "App\\FOO"
        ),
        "Expected the declaration of App\\FOO, got {:?}",
        hit.kind
    );
    assert_eq!(
        (hit.start, hit.end),
        (name_offset, name_offset + "App\\\\FOO".len() as u32),
        "the span covers the whole escaped literal since nothing needs trimming off the front"
    );
}

#[test]
fn define_call_with_an_escaped_leading_backslash_strips_only_the_marker() {
    // `\\App\\FOO` decodes to `\App\FOO` — a leading FQN marker in front of
    // a namespaced name. Only the two raw bytes behind that marker should
    // be trimmed from the front of the span.
    let php = "<?php\ndefine('\\\\App\\\\FOO', 1);\n";
    let map = parse_and_extract(php);

    let quote_offset = php.find("define('").unwrap() as u32 + "define('".len() as u32;
    let hit = map
        .lookup(quote_offset + 2)
        .expect("an escaped FQN-prefixed define() names a constant");
    assert!(
        matches!(
            hit.kind,
            SymbolKind::ConstantReference { ref name, is_definition: true } if name == "App\\FOO"
        ),
        "Expected the declaration of App\\FOO, got {:?}",
        hit.kind
    );
    assert_eq!(
        (hit.start, hit.end),
        (
            quote_offset + 2,
            quote_offset + "\\\\App\\\\FOO".len() as u32
        ),
        "the leading escaped backslash (2 raw bytes) is trimmed, the rest of the literal is kept"
    );
}

#[test]
fn defined_call_names_the_constant_it_checks() {
    let php = "<?php\nif (defined('FOO')) {}\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("FOO").unwrap() as u32;
    let hit = map.lookup(name_offset).expect("defined() names a constant");
    assert!(
        matches!(
            hit.kind,
            SymbolKind::ConstantReference {
                ref name,
                is_definition: false,
            } if name == "\\FOO"
        ),
        "Expected a use of the global FOO, got {:?}",
        hit.kind
    );
}

#[test]
fn constant_call_names_the_constant_it_reads() {
    let php = "<?php\necho constant('FOO');\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("FOO").unwrap() as u32;
    let hit = map
        .lookup(name_offset)
        .expect("constant() names a constant");
    assert!(
        matches!(
            hit.kind,
            SymbolKind::ConstantReference {
                ref name,
                is_definition: false,
            } if name == "\\FOO"
        ),
        "Expected a use of the global FOO, got {:?}",
        hit.kind
    );
}

#[test]
fn constant_call_naming_a_class_constant_declares_nothing() {
    // `constant('Foo::BAR')` names a class constant, not a global one; the
    // member half belongs to `MemberAccess`, which this does not emit.
    let php = "<?php\necho constant('Foo::BAR');\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("Foo::BAR").unwrap() as u32;
    assert!(
        map.lookup(name_offset).is_none(),
        "A class constant name should declare nothing, got {:?}",
        map.lookup(name_offset).map(|hit| &hit.kind)
    );
}

#[test]
fn defined_call_with_a_non_literal_name_declares_nothing() {
    let php = "<?php\nfunction t(string $name) { defined($name); }\n";
    let map = parse_and_extract(php);

    let name_offset = php.rfind("$name").unwrap() as u32;
    let hit = map.lookup(name_offset).expect("the variable is navigable");
    assert!(
        matches!(hit.kind, SymbolKind::Variable { .. }),
        "Expected a variable, got {:?}",
        hit.kind
    );
}

#[test]
fn unquoted_offset_in_string_interpolation_is_not_a_class_reference() {
    // `"$data[code]"` reads `code` as the string key `'code'`, so the
    // offset is neither a constant nor a class name.
    let php = "<?php\nfunction t(array $data) { echo \"a $data[code] b\"; }\n";
    let map = parse_and_extract(php);

    let key_offset = php.find("code").unwrap() as u32;
    assert!(
        map.lookup(key_offset).is_none(),
        "Unquoted interpolation offset should not be a symbol, got {:?}",
        map.lookup(key_offset).map(|hit| &hit.kind)
    );
}

#[test]
fn constant_array_key_outside_interpolation_stays_a_constant_reference() {
    // The interpolation fix skips an index that is still a bare
    // `Identifier`, which relies on the parser promoting a real constant
    // key to `ConstantAccess`.  Pin that invariant: a constant key must
    // keep resolving so go-to-definition and find-references work on it.
    let php = "<?php\nfunction t(array $data) { echo $data[MY_KEY]; }\n";
    let map = parse_and_extract(php);

    let key_offset = php.find("MY_KEY").unwrap() as u32;
    let hit = map.lookup(key_offset);
    assert!(hit.is_some(), "Should find MY_KEY as ConstantReference");
    if let SymbolKind::ConstantReference {
        ref name,
        is_definition,
    } = hit.unwrap().kind
    {
        assert_eq!(name, "MY_KEY");
        assert!(!is_definition);
    } else {
        panic!(
            "Expected ConstantReference for MY_KEY, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn dollar_brace_interpolation_names_the_variable_not_a_class() {
    // `"${data}"` names the variable `$data`, so the bare word is a
    // variable reference rather than a class name.
    let php = "<?php\nfunction t(array $data) { echo \"a ${data} b\"; }\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("${data").unwrap() as u32 + 2;
    let hit = map.lookup(name_offset);
    assert!(hit.is_some(), "Should find the ${{data}} name");
    if let SymbolKind::CompactVariable { ref name } = hit.unwrap().kind {
        assert_eq!(name, "data");
    } else {
        panic!(
            "Expected CompactVariable for ${{data}}, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn dollar_brace_interpolation_with_offset_keeps_both_parts() {
    // In `"${data['code']}"` the offset is a real expression, so the name
    // is the variable and the quoted key stays a literal.
    let php = "<?php\nfunction t(array $data) { echo \"a ${data['code']} b\"; }\n";
    let map = parse_and_extract(php);

    let name_offset = php.find("${data").unwrap() as u32 + 2;
    let hit = map.lookup(name_offset);
    assert!(
        matches!(
            hit.map(|h| &h.kind),
            Some(SymbolKind::CompactVariable { .. })
        ),
        "Expected CompactVariable for the ${{data['code']}} name, got {:?}",
        hit.map(|h| &h.kind)
    );

    let key_offset = php.find("'code'").unwrap() as u32 + 1;
    assert!(
        map.lookup(key_offset).is_none(),
        "A quoted offset is a literal, got {:?}",
        map.lookup(key_offset).map(|h| &h.kind)
    );
}

#[test]
fn variable_variable_outside_a_string_still_extracts_its_expression() {
    // `${$name}` is a real variable-variable: the inner expression must
    // still be extracted, so `$name` resolves.
    let php = "<?php\nfunction t(string $name) { echo ${$name}; }\n";
    let map = parse_and_extract(php);

    let inner_offset = php.find("${$name}").unwrap() as u32 + 2;
    let hit = map.lookup(inner_offset);
    assert!(hit.is_some(), "Should find $name inside ${{$name}}");
    if let SymbolKind::Variable { ref name } = hit.unwrap().kind {
        assert_eq!(name, "name");
    } else {
        panic!("Expected Variable for $name, got {:?}", hit.unwrap().kind);
    }
}

// ── Pipe operator ───────────────────────────────────────────────────────────

// Note: PHP 8.5 pipe operator support. The parser may or may not handle
// this syntax depending on the mago_syntax version. The extraction code
// is in place for when it does.

// ── First-class callable / partial application ──────────────────────────────

#[test]
fn first_class_callable_function_produces_function_call() {
    let php = "<?php\nfunction t() { $fn = strlen(...); }\n";
    let map = parse_and_extract(php);

    let strlen_offset = php.find("strlen").unwrap() as u32;
    let hit = map.lookup(strlen_offset);
    assert!(hit.is_some(), "Should find strlen in first-class callable");
    if let SymbolKind::FunctionCall { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "strlen");
    } else {
        panic!(
            "Expected FunctionCall for strlen, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn first_class_callable_static_method_produces_member_access() {
    let php = "<?php\nfunction t() { $fn = Foo::bar(...); }\n";
    let map = parse_and_extract(php);

    // `Foo` should be a ClassReference.
    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit_foo = map.lookup(foo_offset);
    assert!(hit_foo.is_some(), "Should find Foo class reference");
    if let SymbolKind::ClassReference { ref name, .. } = hit_foo.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassReference for Foo");
    }

    // `bar` should be a MemberAccess.
    let bar_offset = php.find("bar").unwrap() as u32;
    let hit_bar = map.lookup(bar_offset);
    assert!(
        hit_bar.is_some(),
        "Should find bar in static first-class callable"
    );
    if let SymbolKind::MemberAccess {
        ref member_name,
        is_static,
        is_method_call,
        ..
    } = hit_bar.unwrap().kind
    {
        assert_eq!(member_name, "bar");
        assert!(is_static);
        assert!(is_method_call);
    } else {
        panic!(
            "Expected MemberAccess for bar, got {:?}",
            hit_bar.unwrap().kind
        );
    }
}

#[test]
fn first_class_callable_instance_method_produces_member_access() {
    let php = "<?php\nfunction t($obj) { $fn = $obj->baz(...); }\n";
    let map = parse_and_extract(php);

    let baz_offset = php.find("baz").unwrap() as u32;
    let hit = map.lookup(baz_offset);
    assert!(
        hit.is_some(),
        "Should find baz in instance first-class callable"
    );
    if let SymbolKind::MemberAccess {
        ref member_name,
        is_static,
        is_method_call,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "baz");
        assert!(!is_static);
        assert!(is_method_call);
    } else {
        panic!("Expected MemberAccess for baz, got {:?}", hit.unwrap().kind);
    }
}

// ── Echo tag (short open tag) ───────────────────────────────────────────────

// Note: `<?= $expr ?>` parsing depends on the parser treating it as an
// EchoTag statement. The extraction code handles it; a full integration
// test would require a PHP file with short echo tags that the parser
// recognises.

// ── Declare statement ───────────────────────────────────────────────────────

#[test]
fn declare_statement_body_extracts_symbols() {
    let php = concat!(
        "<?php\n",
        "declare(strict_types=1);\n",
        "function test(Foo $x) {}\n",
    );
    let map = parse_and_extract(php);

    let foo_offset = php.find("Foo").unwrap() as u32;
    let hit = map.lookup(foo_offset);
    assert!(hit.is_some(), "Should find Foo after declare statement");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Foo");
    } else {
        panic!("Expected ClassReference for Foo");
    }
}

#[test]
fn docblock_array_shape_value_type_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "class Pen {}\n",
        "/**\n",
        " * @return array{logger: Pen, debug: bool}\n",
        " */\n",
        "function getConfig(): array { return []; }\n",
    );
    let map = parse_and_extract(php);

    let pen_offset = php.find("Pen, debug").unwrap() as u32;
    let hit = map.lookup(pen_offset);
    assert!(
        hit.is_some(),
        "Should find Pen inside array shape value type"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Pen");
    } else {
        panic!(
            "Expected ClassReference for Pen, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn docblock_array_shape_multiple_class_values() {
    let php = concat!(
        "<?php\n",
        "class Logger {}\n",
        "class Mailer {}\n",
        "/**\n",
        " * @return array{log: Logger, mail: Mailer}\n",
        " */\n",
        "function services(): array { return []; }\n",
    );
    let map = parse_and_extract(php);

    // Check Logger
    let logger_offset = php.find("Logger, mail").unwrap() as u32;
    let hit = map.lookup(logger_offset);
    assert!(hit.is_some(), "Should find Logger in array shape");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Logger");
    } else {
        panic!("Expected ClassReference for Logger");
    }

    // Check Mailer
    let mailer_offset = php.find("Mailer}").unwrap() as u32;
    let hit = map.lookup(mailer_offset);
    assert!(hit.is_some(), "Should find Mailer in array shape");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Mailer");
    } else {
        panic!("Expected ClassReference for Mailer");
    }
}

#[test]
fn docblock_object_shape_value_type_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "class User {}\n",
        "/**\n",
        " * @return object{owner: User, active: bool}\n",
        " */\n",
        "function getProfile(): object { return (object)[]; }\n",
    );
    let map = parse_and_extract(php);

    let user_offset = php.find("User, active").unwrap() as u32;
    let hit = map.lookup(user_offset);
    assert!(
        hit.is_some(),
        "Should find User inside object shape value type"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "User");
    } else {
        panic!("Expected ClassReference for User");
    }
}

#[test]
fn docblock_array_shape_scalar_value_not_navigable() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @return array{name: string, count: int}\n",
        " */\n",
        "function getData(): array { return []; }\n",
    );
    let map = parse_and_extract(php);

    let string_offset = php.find("string, count").unwrap() as u32;
    let hit = map.lookup(string_offset);
    assert!(
        hit.is_none(),
        "Scalar 'string' inside array shape should not be navigable"
    );
}

#[test]
fn docblock_array_shape_optional_key_value_produces_class_reference() {
    let php = concat!(
        "<?php\n",
        "class Widget {}\n",
        "/**\n",
        " * @return array{item?: Widget}\n",
        " */\n",
        "function maybeWidget(): array { return []; }\n",
    );
    let map = parse_and_extract(php);

    let widget_offset = php.find("Widget}").unwrap() as u32;
    let hit = map.lookup(widget_offset);
    assert!(
        hit.is_some(),
        "Should find Widget in optional array shape entry"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Widget");
    } else {
        panic!("Expected ClassReference for Widget");
    }
}

#[test]
fn docblock_array_shape_nested_generic_value() {
    let php = concat!(
        "<?php\n",
        "class Item {}\n",
        "/**\n",
        " * @return array{items: list<Item>, total: int}\n",
        " */\n",
        "function paginated(): array { return []; }\n",
    );
    let map = parse_and_extract(php);

    let item_offset = php.find("Item>, total").unwrap() as u32;
    let hit = map.lookup(item_offset);
    assert!(
        hit.is_some(),
        "Should find Item inside generic within array shape"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Item");
    } else {
        panic!("Expected ClassReference for Item");
    }
}

#[test]
fn arrow_fn_body_scope_suppresses_outer_call_site() {
    let src = concat!(
        "<?php\n",
        "class Collection {\n",
        "    /** @param callable(mixed): mixed $callback */\n",
        "    public function each(callable $callback): static { return $this; }\n",
        "}\n",
        "class ReviewModel {\n",
        "    public float $percentage = 0.0;\n",
        "    public int $count = 0;\n",
        "}\n",
        "$ratings = new Collection();\n",
        "$total = 10;\n",
        "$ratings->each(fn(ReviewModel $model): float => $model->percentage = $total > 0 ? ($model->count / $total) * 100 : 0.0);\n",
    );
    let sm = parse_and_extract(src);

    // Find the `each(` call site.
    let each_cs = sm
        .call_sites
        .iter()
        .find(|cs| cs.call_expression.contains("each"))
        .expect("should have a call site for each()");

    // The cursor at col 60 on line 11 is inside the arrow fn body.
    // Compute a byte offset in the arrow fn body region (past `=>`).
    let arrow_body_marker = src.find("$model->percentage").unwrap() as u32;

    // There should be a body scope (arrow fn `=>`) starting inside each()'s args.
    let has_nested = sm.is_inside_nested_scope_of_call(arrow_body_marker, each_cs);
    assert!(
        has_nested,
        "Cursor at offset {} should be inside a nested body scope of each() call (args {}..{}), body_scopes: {:?}",
        arrow_body_marker, each_cs.args_start, each_cs.args_end, sm.body_scopes,
    );
}

#[test]
fn nested_call_sites_keep_their_own_arguments() {
    let src = "<?php\nouter(inner($x, ...$rest), first: 1, second: 2);\n";
    let sm = parse_and_extract(src);
    let sites: Vec<_> = sm.call_sites.iter().collect();
    assert_eq!(sites.len(), 2);
    let (outer, inner) = (sites[0], sites[1]);

    assert_eq!(outer.call_expression, "outer");
    assert_eq!(outer.arg_count, 3);
    assert_eq!(outer.comma_offsets.len(), 2);
    assert_eq!(outer.arg_offsets[0], src.find("inner").unwrap() as u32);
    assert_eq!(outer.named_arg_indices, [1, 2]);
    assert_eq!(
        outer.named_arg_names.iter().collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert_eq!(outer.named_arg_names.get(1), Some("second"));
    assert!(!outer.has_unpacking);

    assert_eq!(inner.call_expression, "inner");
    assert_eq!(inner.arg_offsets[1], src.find("...").unwrap() as u32);
    assert_eq!(inner.spread_arg_indices, [1]);
    assert!(inner.named_arg_names.iter().next().is_none());
    assert!(inner.has_unpacking);
}

// ── @see tag symbol extraction tests ────────────────────────────────────────

#[test]
fn see_tag_class_reference() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see UserService\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("UserService").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some(), "Should find UserService from @see tag");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "UserService");
    } else {
        panic!("Expected ClassReference for @see UserService");
    }
}

#[test]
fn see_tag_fqn_class_reference() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see \\App\\Models\\User\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("\\App\\Models\\User").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some(), "Should find FQN class from @see tag");
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "App\\Models\\User");
        assert!(is_fqn, "Leading backslash should set is_fqn");
    } else {
        panic!("Expected ClassReference for @see \\App\\Models\\User");
    }
}

#[test]
fn see_tag_member_method() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see Order::getTotal()\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    // The class part should produce a ClassReference.
    let class_offset = php.find("Order").unwrap() as u32;
    let hit = map.lookup(class_offset);
    assert!(
        hit.is_some(),
        "Should find Order from @see Order::getTotal()"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Order");
    } else {
        panic!("Expected ClassReference for Order");
    }

    // The member part should produce a MemberAccess.
    let member_offset = php.find("getTotal").unwrap() as u32;
    let hit = map.lookup(member_offset);
    assert!(
        hit.is_some(),
        "Should find getTotal from @see Order::getTotal()"
    );
    if let SymbolKind::MemberAccess {
        ref subject_text,
        ref member_name,
        is_static,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(subject_text.as_str(mapped(&map, php)), "Order");
        assert_eq!(member_name, "getTotal");
        assert!(is_static, "@see members are treated as static access");
    } else {
        panic!("Expected MemberAccess for getTotal");
    }
}

#[test]
fn see_tag_member_hash_fragment() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see Order#getTotal\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    // The class part should produce a ClassReference.
    let class_offset = php.find("Order").unwrap() as u32;
    let hit = map.lookup(class_offset);
    assert!(hit.is_some(), "Should find Order from @see Order#getTotal");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Order");
    } else {
        panic!("Expected ClassReference for Order");
    }

    // The member part should produce a MemberAccess, not part of the class name.
    let member_offset = php.find("getTotal").unwrap() as u32;
    let hit = map.lookup(member_offset);
    assert!(
        hit.is_some(),
        "Should find getTotal from @see Order#getTotal"
    );
    if let SymbolKind::MemberAccess {
        ref subject_text,
        ref member_name,
        is_static,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(subject_text.as_str(mapped(&map, php)), "Order");
        assert_eq!(member_name, "getTotal");
        assert!(!is_static, "@see `#` fragments are instance members");
    } else {
        panic!("Expected MemberAccess for getTotal");
    }
}

#[test]
fn see_tag_member_property() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see Order::$channel_type\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    // The class part should produce a ClassReference.
    let class_offset = php.find("Order").unwrap() as u32;
    let hit = map.lookup(class_offset);
    assert!(hit.is_some(), "Should find Order from @see tag");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Order");
    } else {
        panic!("Expected ClassReference for Order");
    }

    // The $channel_type part should produce a MemberAccess.
    let prop_offset = php.find("$channel_type").unwrap() as u32;
    let hit = map.lookup(prop_offset);
    assert!(hit.is_some(), "Should find $channel_type from @see tag");
    if let SymbolKind::MemberAccess {
        ref subject_text,
        ref member_name,
        is_static,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(subject_text.as_str(mapped(&map, php)), "Order");
        assert_eq!(member_name, "channel_type");
        assert!(is_static);
    } else {
        panic!("Expected MemberAccess for $channel_type");
    }
}

#[test]
fn see_tag_member_constant() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see Order::STATUS_PENDING\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let const_offset = php.find("STATUS_PENDING").unwrap() as u32;
    let hit = map.lookup(const_offset);
    assert!(
        hit.is_some(),
        "Should find STATUS_PENDING from @see Order::STATUS_PENDING"
    );
    if let SymbolKind::MemberAccess {
        ref subject_text,
        ref member_name,
        is_static,
        ..
    } = hit.unwrap().kind
    {
        assert_eq!(subject_text.as_str(mapped(&map, php)), "Order");
        assert_eq!(member_name, "STATUS_PENDING");
        assert!(is_static);
    } else {
        panic!("Expected MemberAccess for STATUS_PENDING");
    }
}

#[test]
fn see_tag_url_skipped() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see https://example.com/docs\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("https://example.com").unwrap() as u32;
    let hit = map.lookup(offset);
    // URLs should NOT produce a symbol span.
    assert!(
        hit.is_none()
            || !matches!(
                hit.unwrap().kind,
                SymbolKind::ClassReference { .. } | SymbolKind::FunctionCall { .. }
            ),
        "URL in @see should not produce a navigable symbol"
    );
}

#[test]
fn see_tag_function_reference() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see fixture()\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("fixture").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some(), "Should find fixture from @see fixture()");
    if let SymbolKind::FunctionCall { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "fixture");
    } else {
        panic!(
            "Expected FunctionCall for fixture, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn see_tag_inline_form() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * Wraps {@see UserService} with caching.\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("UserService").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some(), "Should find UserService from inline @see");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "UserService");
    } else {
        panic!("Expected ClassReference for inline @see UserService");
    }
}

#[test]
fn see_tag_inline_function_reference() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * Wraps {@see fixture()} with extra logic.\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("fixture").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(
        hit.is_some(),
        "Should find fixture from inline {{@see fixture()}}"
    );
    if let SymbolKind::FunctionCall { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "fixture");
    } else {
        panic!(
            "Expected FunctionCall for inline @see fixture(), got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn see_tag_inline_member_reference() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * Uses {@see Order::getTotal()} internally.\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let class_offset = php.find("Order").unwrap() as u32;
    let hit = map.lookup(class_offset);
    assert!(hit.is_some(), "Should find Order from inline @see");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Order");
    } else {
        panic!("Expected ClassReference for Order in inline @see");
    }

    let member_offset = php.find("getTotal").unwrap() as u32;
    let hit = map.lookup(member_offset);
    assert!(hit.is_some(), "Should find getTotal from inline @see");
    if let SymbolKind::MemberAccess {
        ref member_name, ..
    } = hit.unwrap().kind
    {
        assert_eq!(member_name, "getTotal");
    } else {
        panic!("Expected MemberAccess for getTotal in inline @see");
    }
}

#[test]
fn link_tag_names_code_like_a_see_tag() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * Runs {@link Order::getTotal()} and {@link Invoice the invoice}.\n",
        " *\n",
        " * @link \\App\\Billing\\Ledger::$open while it is open\n",
        " * @param int $id see {@link shipping()}\n",
        " */\n",
        "function pay(int $id): void {}\n",
    );
    let map = parse_and_extract(php);
    let named = |text: &str| {
        let span = map.lookup(php.find(text).unwrap() as u32);
        match &span.unwrap_or_else(|| panic!("nothing at {text}")).kind {
            SymbolKind::ClassReference { name, .. } => format!("class {name}"),
            SymbolKind::MemberAccess { member_name, .. } => format!("member {member_name}"),
            SymbolKind::FunctionCall { name, .. } => format!("function {name}"),
            other => panic!("{other:?} at {text}"),
        }
    };

    assert_eq!(named("Order"), "class Order");
    assert_eq!(named("getTotal"), "member getTotal");
    assert_eq!(named("Invoice"), "class Invoice");
    assert_eq!(named("\\App"), "class App\\Billing\\Ledger");
    assert_eq!(named("$open"), "member open");
    assert_eq!(named("shipping"), "function shipping");
}

#[test]
fn link_tag_address_names_nothing() {
    for address in [
        "https://example.com/Order::getTotal",
        "example.com/Order::getTotal",
        "www.example.com",
        "Example.com",
        "mailto:team@example.com",
        "localhost:8080",
        "localhost",
        "api",
        "../docs/Order.md",
        "docs/Order.php",
        "#getTotal",
        "Issue#123",
        "fe80::1",
        "C:\\docs\\Order",
        "\\\\server\\docs",
        "https://en.wikipedia.org/wiki/Order_(business)",
        "[Order](https://example.com)",
        "Order::getTotal(true)",
    ] {
        for tag in [
            format!("@link {address} Order"),
            format!("See {{@link {address}}}."),
        ] {
            let php = format!("<?php\n/**\n * {tag}\n */\nfunction pay(): void {{}}\n");
            let map = parse_and_extract(&php);
            let start = php.find(address).unwrap();
            for offset in start..start + address.len() {
                let named = map
                    .lookup(offset as u32)
                    .filter(|span| !matches!(span.kind, SymbolKind::Keyword));
                assert!(named.is_none(), "{tag}: {:?}", named.unwrap().kind);
            }
        }
    }
}

#[test]
fn see_tag_nested_inline_form() {
    // A `{@see ...}` nested inside another inline tag's own text. A raw
    // string scan for the next `}` after `{@see ` would stop at the inner
    // tag's closing brace and never discover `Bar` as its own reference; the
    // CST walk recurses into the outer tag's description and finds it.
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * See {@see Baz, also {@see Bar}} for details.\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let bar_offset = php.find("Bar").unwrap() as u32;
    let hit = map.lookup(bar_offset);
    assert!(hit.is_some(), "Should find Bar from the nested inline @see");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Bar");
    } else {
        panic!(
            "Expected ClassReference for nested inline @see Bar, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn see_tag_inline_in_tag_description() {
    // A `{@see ...}` in the free-text description of an unrelated tag (not
    // in the free text before the first tag, and not a `@see` tag itself).
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @throws RuntimeException When it fails, {@see Recovery} may help.\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("Recovery").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(
        hit.is_some(),
        "Should find Recovery from inline @see in a @throws description"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Recovery");
    } else {
        panic!(
            "Expected ClassReference for Recovery, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn see_tag_scalar_type_not_navigable() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see string\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    // Find the "string" that is part of the @see tag, not the one
    // from the class keyword.
    let see_line = php.find("@see string").unwrap();
    let string_offset = (see_line + "@see ".len()) as u32;
    let hit = map.lookup(string_offset);
    assert!(
        hit.is_none()
            || !matches!(
                hit.unwrap().kind,
                SymbolKind::ClassReference { .. } | SymbolKind::FunctionCall { .. }
            ),
        "Scalar type 'string' in @see should not produce a navigable symbol"
    );
}

#[test]
fn see_tag_multiple_on_same_docblock() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see UserService\n",
        " * @see OrderService\n",
        " */\n",
        "class Foo {}\n",
    );
    let map = parse_and_extract(php);

    let user_offset = php.find("UserService").unwrap() as u32;
    let hit = map.lookup(user_offset);
    assert!(hit.is_some(), "Should find UserService");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "UserService");
    } else {
        panic!("Expected ClassReference for UserService");
    }

    let order_offset = php.find("OrderService").unwrap() as u32;
    let hit = map.lookup(order_offset);
    assert!(hit.is_some(), "Should find OrderService");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "OrderService");
    } else {
        panic!("Expected ClassReference for OrderService");
    }
}

#[test]
fn see_tag_qualified_member_spans_aligned() {
    // A qualified-but-not-FQN reference (`App\Foo::bar()`) gets a synthetic
    // leading `\` for FQN handling. The emitted spans must still align with
    // the original source bytes, not be shifted by the synthetic prefix.
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see App\\Foo::bar()\n",
        " */\n",
        "class Baz {}\n",
    );
    let map = parse_and_extract(php);

    // Class portion: span must start at `App` and end right after `App\Foo`.
    let class_offset = php.find("App\\Foo").unwrap() as u32;
    let hit = map
        .lookup(class_offset)
        .expect("Should find App\\Foo class");
    assert_eq!(hit.start, class_offset, "class span start aligned");
    assert_eq!(
        hit.end,
        class_offset + "App\\Foo".len() as u32,
        "class span end must not overshoot by the synthetic prefix"
    );
    // The qualified reference must be marked fully-qualified so downstream
    // consumers do not re-prefix the current namespace and double it.
    match hit.kind {
        SymbolKind::ClassReference {
            ref name, is_fqn, ..
        } => {
            assert_eq!(name, "App\\Foo");
            assert!(is_fqn, "qualified @see class reference must be is_fqn");
        }
        ref other => panic!("Expected ClassReference for App\\Foo, got {:?}", other),
    }

    // Member portion: lookup at the exact `bar` offset must succeed (a
    // one-byte shift would make this miss).
    let member_offset = php.find("bar").unwrap() as u32;
    let hit = map.lookup(member_offset).expect("Should find bar member");
    assert_eq!(hit.start, member_offset, "member span start aligned");
    assert_eq!(
        hit.end,
        member_offset + "bar".len() as u32,
        "member span end aligned"
    );
    if let SymbolKind::MemberAccess {
        ref member_name, ..
    } = hit.kind
    {
        assert_eq!(member_name, "bar");
    } else {
        panic!("Expected MemberAccess for bar");
    }
}

#[test]
fn see_tag_self_member_spans_emitted() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    public function bar(): void {}\n",
        "    /**\n",
        "     * @see self::bar()\n",
        "     */\n",
        "    public function baz(): void {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let self_offset = php.find("self::bar").unwrap() as u32;
    let self_hit = map.lookup(self_offset).expect("Should find self keyword");
    match self_hit.kind {
        SymbolKind::SelfStaticParent(kind) => {
            assert_eq!(kind, SelfStaticParentKind::Self_);
        }
        ref other => panic!("Expected SelfStaticParent for self, got {:?}", other),
    }

    let bar_offset = php.rfind("bar()").unwrap() as u32;
    let bar_hit = map.lookup(bar_offset).expect("Should find bar member");
    match &bar_hit.kind {
        SymbolKind::MemberAccess {
            subject_text,
            member_name,
            is_static,
            docblock_ref,
            ..
        } => {
            assert_eq!(subject_text.as_str(mapped(&map, php)), "self");
            assert_eq!(member_name, "bar");
            assert!(*is_static);
            assert_eq!(*docblock_ref, DocblockMemberRef::See);
        }
        other => panic!("Expected MemberAccess for bar, got {:?}", other),
    }
}

#[test]
fn see_tag_qualified_class_span_aligned() {
    // A bare qualified class reference (no `::`) also gets the synthetic
    // prefix; its span must not overshoot.
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * @see App\\Models\\User\n",
        " */\n",
        "class Baz {}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("App\\Models\\User").unwrap() as u32;
    let hit = map.lookup(offset).expect("Should find App\\Models\\User");
    assert_eq!(hit.start, offset, "class span start aligned");
    assert_eq!(
        hit.end,
        offset + "App\\Models\\User".len() as u32,
        "class span end must not overshoot by the synthetic prefix"
    );
}

#[test]
fn see_tag_on_method_docblock() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    /**\n",
        "     * @see BarService\n",
        "     */\n",
        "    public function test() {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("BarService").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(hit.is_some(), "Should find BarService on method docblock");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "BarService");
    } else {
        panic!("Expected ClassReference for BarService");
    }
}

#[test]
fn see_tag_on_property_docblock() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    /**\n",
        "     * @see CacheDriver\n",
        "     */\n",
        "    private $cache;\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let offset = php.find("CacheDriver").unwrap() as u32;
    let hit = map.lookup(offset);
    assert!(
        hit.is_some(),
        "Should find CacheDriver on property docblock"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "CacheDriver");
    } else {
        panic!("Expected ClassReference for CacheDriver");
    }
}

#[test]
fn property_attribute_class_reference() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    #[\\Assert\\NotBlank]\n",
        "    public string $name;\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let attr_offset = php.find("\\Assert\\NotBlank").unwrap() as u32;
    let hit = map.lookup(attr_offset);
    assert!(
        hit.is_some(),
        "Should find attribute class reference on property"
    );
    if let SymbolKind::ClassReference {
        ref name, is_fqn, ..
    } = hit.unwrap().kind
    {
        assert_eq!(name, "Assert\\NotBlank");
        assert!(is_fqn);
    } else {
        panic!(
            "Expected ClassReference for property attribute, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn hooked_property_attribute_class_reference() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    #[\\Assert\\Email]\n",
        "    public string $email {\n",
        "        set { $this->email = strtolower($value); }\n",
        "    }\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let attr_offset = php.find("\\Assert\\Email").unwrap() as u32;
    let hit = map.lookup(attr_offset);
    assert!(
        hit.is_some(),
        "Should find attribute class reference on hooked property"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Assert\\Email");
    } else {
        panic!(
            "Expected ClassReference for hooked property attribute, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn class_constant_attribute_class_reference() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    #[\\Deprecated]\n",
        "    const OLD_NAME = 'old';\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let attr_offset = php.find("\\Deprecated").unwrap() as u32;
    let hit = map.lookup(attr_offset);
    assert!(
        hit.is_some(),
        "Should find attribute class reference on class constant"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Deprecated");
    } else {
        panic!(
            "Expected ClassReference for constant attribute, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn parameter_attribute_class_reference() {
    let php = concat!(
        "<?php\n",
        "function handle(#[\\SensitiveParameter] string $secret): void {}\n",
    );
    let map = parse_and_extract(php);

    let attr_offset = php.find("\\SensitiveParameter").unwrap() as u32;
    let hit = map.lookup(attr_offset);
    assert!(
        hit.is_some(),
        "Should find attribute class reference on parameter"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "SensitiveParameter");
    } else {
        panic!(
            "Expected ClassReference for parameter attribute, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn method_parameter_attribute_class_reference() {
    let php = concat!(
        "<?php\n",
        "class Svc {\n",
        "    public function run(#[\\Autowire] Logger $log): void {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let attr_offset = php.find("\\Autowire").unwrap() as u32;
    let hit = map.lookup(attr_offset);
    assert!(
        hit.is_some(),
        "Should find attribute class reference on method parameter"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Autowire");
    } else {
        panic!(
            "Expected ClassReference for method parameter attribute, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn enum_case_attribute_class_reference() {
    let php = concat!(
        "<?php\n",
        "enum Status: string {\n",
        "    #[\\Deprecated]\n",
        "    case Legacy = 'legacy';\n",
        "    case Active = 'active';\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let attr_offset = php.find("\\Deprecated").unwrap() as u32;
    let hit = map.lookup(attr_offset);
    assert!(
        hit.is_some(),
        "Should find attribute class reference on enum case"
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Deprecated");
    } else {
        panic!(
            "Expected ClassReference for enum case attribute, got {:?}",
            hit.unwrap().kind
        );
    }
}

#[test]
fn multiple_property_attributes() {
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    #[\\Assert\\NotBlank, \\Assert\\Length(max: 255)]\n",
        "    public string $title;\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    let nb_offset = php.find("\\Assert\\NotBlank").unwrap() as u32;
    let hit = map.lookup(nb_offset);
    assert!(hit.is_some(), "Should find first property attribute");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Assert\\NotBlank");
    } else {
        panic!("Expected ClassReference for first attribute");
    }

    let len_offset = php.find("\\Assert\\Length").unwrap() as u32;
    let hit = map.lookup(len_offset);
    assert!(hit.is_some(), "Should find second property attribute");
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Assert\\Length");
    } else {
        panic!("Expected ClassReference for second attribute");
    }
}

#[test]
fn docblock_star_wildcard_in_generic_produces_correct_spans() {
    // PHPStan `*` wildcards in generic positions must not cause the
    // entire type string to become a single broken ClassReference.
    // Instead, the base class and other named generic args should
    // produce individual navigable spans.
    let php = concat!(
        "<?php\n",
        "class Foo {\n",
        "    /**\n",
        "     * @param Relation<Model, *, *>|string $rel\n",
        "     */\n",
        "    public function bar($rel): void {}\n",
        "}\n",
    );
    let map = parse_and_extract(php);

    // Find the `Relation` class reference span.
    let relation_offset = php.find("Relation<").unwrap() as u32;
    let hit = map.lookup(relation_offset);
    assert!(
        hit.is_some(),
        "Should find ClassReference for Relation at offset {}",
        relation_offset
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Relation", "Base class name should be 'Relation'");
    } else {
        panic!(
            "Expected ClassReference for Relation, got {:?}",
            hit.unwrap().kind
        );
    }

    // Find the `Model` class reference inside the generic args.
    let model_offset = php.find("Model, *").unwrap() as u32;
    let hit = map.lookup(model_offset);
    assert!(
        hit.is_some(),
        "Should find ClassReference for Model at offset {}",
        model_offset
    );
    if let SymbolKind::ClassReference { ref name, .. } = hit.unwrap().kind {
        assert_eq!(name, "Model", "Generic arg should be 'Model'");
    } else {
        panic!(
            "Expected ClassReference for Model, got {:?}",
            hit.unwrap().kind
        );
    }

    // Verify that no span has the full unparsed type string as its name
    // (this was the bug: the entire "Relation<Model, *, *>|string" was
    // emitted as one ClassReference).
    for span in &map.spans {
        if let SymbolKind::ClassReference { ref name, .. } = span.kind {
            assert!(
                !name.contains('<') && !name.contains('*'),
                "ClassReference name must not contain raw generic syntax or wildcards, got: {}",
                name
            );
        }
    }
}

// ── array-callable spans ────────────────────────────────────────────

#[test]
fn array_callable_class_const_emits_member_access() {
    // `[Controller::class, 'method']` — the Laravel route/controller-action
    // shape. Cursor on the method string should resolve as a member access.
    let php = "<?php\nRoute::get('/', [IndexPageController::class, 'indexPage']);\n";
    let map = parse_and_extract(php);
    let offset = php.find("indexPage']").unwrap() as u32;
    let hit = map.lookup(offset).expect("span at method string");
    match &hit.kind {
        SymbolKind::MemberAccess {
            subject_text,
            member_name,
            is_static,
            is_method_call,
            ..
        } => {
            assert_eq!(
                subject_text.as_str(mapped(&map, php)),
                "IndexPageController"
            );
            assert_eq!(member_name, "indexPage");
            assert!(*is_static);
            assert!(*is_method_call);
        }
        other => panic!("Expected MemberAccess, got {:?}", other),
    }
}

#[test]
fn array_callable_variable_emits_instance_member_access() {
    // `[$this, 'method']` and `[$obj, 'method']` — instance-style callables.
    let php = "<?php\n$cb = [$this, 'handle'];\n";
    let map = parse_and_extract(php);
    let offset = php.find("handle']").unwrap() as u32;
    let hit = map.lookup(offset).expect("span at method string");
    match &hit.kind {
        SymbolKind::MemberAccess {
            subject_text,
            member_name,
            is_static,
            ..
        } => {
            assert_eq!(subject_text.as_str(mapped(&map, php)), "$this");
            assert_eq!(member_name, "handle");
            assert!(!*is_static);
        }
        other => panic!("Expected MemberAccess, got {:?}", other),
    }
}

#[test]
fn two_string_array_names_a_method_unless_a_framework_reads_it() {
    // `['foo', 'bar']` is the callable `foo::bar` to PHP, whatever namespace
    // it is written in.
    let php = "<?php\nnamespace App;\n$x = ['foo', 'bar'];\n";
    let map = parse_and_extract(php);
    let offset = php.find("bar']").unwrap() as u32;
    match map.lookup(offset).map(|s| &s.kind) {
        Some(SymbolKind::MemberAccess {
            subject_text,
            is_static: true,
            ..
        }) => assert_eq!(subject_text.as_str(mapped(&map, php)), "\\foo"),
        other => panic!("Expected MemberAccess, got {other:?}"),
    }
    // A list `compact()` reads names variables, in either string.
    let php = "<?php\n$foo = $bar = 1;\ncompact(['foo', 'bar']);\n";
    let map = parse_and_extract(php);
    let offset = php.find("bar']").unwrap() as u32;
    assert!(
        matches!(
            map.lookup(offset).map(|s| &s.kind),
            Some(SymbolKind::CompactVariable { .. })
        ),
        "{:?}",
        map.lookup(offset)
    );
}

#[test]
fn array_callable_ignores_non_identifier_method_string() {
    // `[$this, 'not a method']` — the second string is not an identifier.
    let php = "<?php\n$x = [$this, 'not a method'];\n";
    let map = parse_and_extract(php);
    let offset = php.find("not a method").unwrap() as u32;
    assert!(
        map.lookup(offset).is_none(),
        "non-identifier string must not emit a member-access span"
    );
}

#[test]
fn array_callable_span_is_marked_as_array_callable() {
    // A `[Class::class, 'method']` span carries the `is_array_callable`
    // flag so diagnostics can distinguish it from a real `::`/`->` access.
    let php = "<?php\nRoute::get('/', [IndexPageController::class, 'indexPage']);\n";
    let map = parse_and_extract(php);
    let offset = php.find("indexPage']").unwrap() as u32;
    let hit = map.lookup(offset).expect("span at method string");
    match &hit.kind {
        SymbolKind::MemberAccess {
            is_array_callable, ..
        } => assert!(
            *is_array_callable,
            "array-callable span should set is_array_callable"
        ),
        other => panic!("Expected MemberAccess, got {:?}", other),
    }
}

#[test]
fn callable_string_names_a_static_method_of_the_fully_qualified_class() {
    let php = "<?php\nnamespace App;\n$f = 'Mail\\Mailer::deliver';\n";
    let map = parse_and_extract(php);
    let source = mapped(&map, php);
    let offset = php.find("deliver").unwrap() as u32;
    let hit = map.lookup(offset).expect("span at the method");
    assert_eq!((hit.start, hit.end), (offset, offset + 7));
    match &hit.kind {
        SymbolKind::MemberAccess {
            subject_text,
            member_name,
            is_static,
            is_array_callable,
            ..
        } => {
            assert_eq!(subject_text.as_str(source), "\\Mail\\Mailer");
            assert_eq!(member_name.as_str(), "deliver");
            assert!(*is_static && *is_array_callable);
        }
        other => panic!("Expected MemberAccess, got {other:?}"),
    }
}

#[test]
fn callable_string_shape_without_a_method_name_is_not_a_callable() {
    for php in [
        "<?php\n$f = '::deliver';\n",
        "<?php\n$f = 'Mailer::deliver::x';\n",
        "<?php\n$f = 'Mail-er::deliver';\n",
        "<?php\n$f = 'Mailer::deliver now';\n",
    ] {
        let map = parse_and_extract(php);
        let offset = php.find("deliver").unwrap() as u32;
        assert!(
            !matches!(
                map.lookup(offset).map(|s| &s.kind),
                Some(SymbolKind::MemberAccess { .. })
            ),
            "{php}"
        );
    }
}

#[cfg(feature = "laravel")]
#[test]
fn a_framework_span_in_a_string_wins_over_a_callable_string() {
    // A namespaced view name has the shape of a callable string, but the
    // view span Laravel reads into it is what the string is.
    let php = "<?php\nreturn view('Admin::dashboard');\n";
    let map = parse_and_extract(php);
    let offset = php.find("dashboard").unwrap() as u32;
    let hit = map.lookup(offset).expect("span in the view name");
    assert!(
        matches!(
            hit.kind,
            SymbolKind::StringKey {
                kind: StringKeyKind::View,
                ..
            }
        ),
        "got {:?}",
        hit.kind
    );
}

#[test]
fn array_callable_reads_any_receiver_expression() {
    for (php, subject, is_static_expected) in [
        (
            "<?php\n$f = [$this->mailer, 'deliver'];\n",
            "$this->mailer",
            false,
        ),
        (
            "<?php\n$f = [$this->mailer(), 'deliver'];\n",
            "$this->mailer()",
            false,
        ),
        (
            "<?php\n$f = [self::$mailer, 'deliver'];\n",
            "self::$mailer",
            false,
        ),
        (
            "<?php\n$f = ['App\\Mailer', 'deliver'];\n",
            "\\App\\Mailer",
            true,
        ),
        ("<?php\n$f = ['parent', 'deliver'];\n", "parent", true),
    ] {
        let map = parse_and_extract(php);
        let source = mapped(&map, php);
        let offset = php.find("deliver").unwrap() as u32;
        let hit = map.lookup(offset).expect("span at the method");
        match &hit.kind {
            SymbolKind::MemberAccess {
                subject_text,
                is_static,
                ..
            } => {
                assert_eq!(subject_text.as_str(source), subject, "{php}");
                assert_eq!(*is_static, is_static_expected, "{php}");
            }
            other => panic!("{php}: expected MemberAccess, got {other:?}"),
        }
    }
    // A constant's value may be anything, so it names no receiver.
    let php = "<?php\n$f = [MAILER, 'deliver'];\n";
    let map = parse_and_extract(php);
    let offset = php.find("deliver").unwrap() as u32;
    assert!(map.lookup(offset).is_none(), "{php}");
}

#[test]
fn real_member_access_is_not_marked_as_array_callable() {
    // A genuine `->method()` access must not carry the array-callable flag.
    let php = "<?php\n$obj->doThing();\n";
    let map = parse_and_extract(php);
    let offset = php.find("doThing").unwrap() as u32;
    let hit = map.lookup(offset).expect("span at method name");
    match &hit.kind {
        SymbolKind::MemberAccess {
            is_array_callable, ..
        } => assert!(
            !*is_array_callable,
            "real member access should not set is_array_callable"
        ),
        other => panic!("Expected MemberAccess, got {:?}", other),
    }
}

/// Two body-less declarations opening no scope of their own still own their
/// parameters: each takes the first definition of the name that follows its
/// own name token, not the other's.
#[test]
fn function_parameter_definition_distinguishes_body_less_declarations() {
    let php = "<?php\ninterface A { public function m(string $x): void; }\nabstract class B { abstract public function n(int $x): int; }\n";
    let map = parse_and_extract(php);

    let declarations: Vec<u32> = php
        .match_indices("function ")
        .map(|(offset, token)| offset as u32 + token.len() as u32)
        .collect();
    let parameters: Vec<u32> = php
        .match_indices("$x")
        .map(|(offset, _)| offset as u32)
        .collect();
    assert_eq!(declarations.len(), 2, "both declarations found");
    assert_eq!(parameters.len(), 2, "both parameters found");

    for (declaration, parameter) in declarations.iter().zip(&parameters) {
        assert_eq!(
            map.function_parameter_definition(*declaration, "x")
                .map(|def| def.offset),
            Some(*parameter),
            "the declaration at byte {declaration} owns the parameter at byte {parameter}"
        );
    }
}

/// A generated fluent chain has no length bound, so neither the walk over
/// its links nor the span of a link may cost a stack frame per link below
/// it.  Property links nest on their receivers just like method calls.
#[test]
fn generated_length_member_chain_does_not_overflow() {
    const LINKS: usize = 40_000;
    let php = format!(
        "<?php function f($a) {{ return $a{}; }}\n",
        "->b()->c".repeat(LINKS)
    );
    let (members, last_subject) = std::thread::Builder::new()
        .stack_size(crate::PARSE_WORKER_STACK_SIZE)
        .spawn(move || {
            let map = parse_and_extract(&php);
            let source = map.source(&php).expect("the map of this source");
            let mut members = 0;
            let mut last = None;
            for span in &map.spans {
                if let SymbolKind::MemberAccess { subject_text, .. } = &span.kind {
                    members += 1;
                    if last.is_none_or(|(start, _)| span.start > start) {
                        last = Some((span.start, subject_text.as_str(source).len()));
                    }
                }
            }
            (members, last.map(|(_, len)| len))
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(members, 2 * LINKS);
    // The last `c` reads everything before it: `$a`, then every link but
    // itself.
    assert_eq!(
        last_subject,
        Some(2 + "->b()->c".len() * LINKS - "->c".len())
    );
}

/// The names of the classes `php` references, in source order.
fn class_references(php: &str) -> Vec<(String, u32)> {
    parse_and_extract(php)
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::ClassReference { name, .. } => Some((name.to_string(), span.start)),
            _ => None,
        })
        .collect()
}

/// An apostrophe opens a quoted string for the PHPDoc grammar, which hides
/// the inline tags up to the next one or the end of the line.
#[test]
fn inline_see_tag_after_an_apostrophe() {
    let php = concat!(
        "<?php\n",
        "/**\n",
        " * It's a {@see UserService}, isn't {@link OrderService} it? {@seealso Nothing}\n",
        " *\n",
        " * It's wrapped: {@see\n",
        " * WrappedService}\n",
        " *\n",
        " * @param int $id The user's {@see UserId}\n",
        " */\n",
        "function find($id) {}\n",
    );
    let expected: Vec<(String, u32)> = ["UserService", "OrderService", "WrappedService", "UserId"]
        .into_iter()
        .map(|name| (name.to_string(), php.find(name).unwrap() as u32))
        .collect();
    assert_eq!(class_references(php), expected);
}
