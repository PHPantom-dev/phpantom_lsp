use super::*;

// ── Keywords ────────────────────────────────────────────────────────

#[test]
fn parse_this() {
    assert_eq!(SubjectExpr::parse("$this"), SubjectExpr::This);
}

#[test]
fn parse_self() {
    assert_eq!(SubjectExpr::parse("self"), SubjectExpr::SelfKw);
}

#[test]
fn parse_static() {
    assert_eq!(SubjectExpr::parse("static"), SubjectExpr::StaticKw);
}

#[test]
fn parse_parent() {
    assert_eq!(SubjectExpr::parse("parent"), SubjectExpr::Parent);
}

// ── Bare variable ───────────────────────────────────────────────────

#[test]
fn parse_bare_variable() {
    assert_eq!(
        SubjectExpr::parse("$user"),
        SubjectExpr::Variable("$user".to_string())
    );
}

#[test]
fn parse_bare_variable_underscore() {
    assert_eq!(
        SubjectExpr::parse("$my_var"),
        SubjectExpr::Variable("$my_var".to_string())
    );
}

// ── Bare class name ─────────────────────────────────────────────────

#[test]
fn parse_bare_class_name() {
    assert_eq!(
        SubjectExpr::parse("User"),
        SubjectExpr::ClassName("User".to_string())
    );
}

#[test]
fn parse_fqn_class_name() {
    assert_eq!(
        SubjectExpr::parse("App\\Models\\User"),
        SubjectExpr::ClassName("App\\Models\\User".to_string())
    );
}

// ── Property chains ─────────────────────────────────────────────────

#[test]
fn parse_this_property() {
    assert_eq!(
        SubjectExpr::parse("$this->name"),
        SubjectExpr::PropertyChain {
            base: Rc::new(SubjectExpr::This),
            property: "name".to_string(),
        }
    );
}

#[test]
fn parse_nullsafe_this_property() {
    assert_eq!(
        SubjectExpr::parse("$this?->name"),
        SubjectExpr::PropertyChain {
            base: Rc::new(SubjectExpr::This),
            property: "name".to_string(),
        }
    );
}

#[test]
fn parse_var_property() {
    assert_eq!(
        SubjectExpr::parse("$user->address"),
        SubjectExpr::PropertyChain {
            base: Rc::new(SubjectExpr::Variable("$user".to_string())),
            property: "address".to_string(),
        }
    );
}

#[test]
fn parse_nested_property_chain() {
    assert_eq!(
        SubjectExpr::parse("$user->address->city"),
        SubjectExpr::PropertyChain {
            base: Rc::new(SubjectExpr::PropertyChain {
                base: Rc::new(SubjectExpr::Variable("$user".to_string())),
                property: "address".to_string(),
            }),
            property: "city".to_string(),
        }
    );
}

#[test]
fn parse_nullsafe_var_property() {
    assert_eq!(
        SubjectExpr::parse("$user?->address"),
        SubjectExpr::PropertyChain {
            base: Rc::new(SubjectExpr::Variable("$user".to_string())),
            property: "address".to_string(),
        }
    );
}

#[test]
fn parse_chain_splits_at_last_arrow_outside_arguments() {
    // The arrows inside the arguments are not where the chain splits.
    assert_eq!(
        SubjectExpr::parse("$a->b($x->y)->c($z->w)"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::MethodCall {
                base: Rc::new(SubjectExpr::CallExpr {
                    callee: Rc::new(SubjectExpr::MethodCall {
                        base: Rc::new(SubjectExpr::Variable("$a".to_string())),
                        method: "b".to_string(),
                    }),
                    args_text: "$x->y".to_string(),
                }),
                method: "c".to_string(),
            }),
            args_text: "$z->w".to_string(),
        }
    );
}

#[test]
fn parse_nullsafe_link_after_call() {
    assert_eq!(
        SubjectExpr::parse("$a->b()?->c"),
        SubjectExpr::PropertyChain {
            base: Rc::new(SubjectExpr::CallExpr {
                callee: Rc::new(SubjectExpr::MethodCall {
                    base: Rc::new(SubjectExpr::Variable("$a".to_string())),
                    method: "b".to_string(),
                }),
                args_text: String::new(),
            }),
            property: "c".to_string(),
        }
    );
}

// ── Static access (enum case / constant) ────────────────────────────

#[test]
fn parse_static_access_enum_case() {
    assert_eq!(
        SubjectExpr::parse("Status::Active"),
        SubjectExpr::StaticAccess {
            class: "Status".to_string(),
            member: "Active".to_string(),
        }
    );
}

#[test]
fn parse_static_access_constant() {
    assert_eq!(
        SubjectExpr::parse("MyClass::SOME_CONST"),
        SubjectExpr::StaticAccess {
            class: "MyClass".to_string(),
            member: "SOME_CONST".to_string(),
        }
    );
}

// ── Call expressions ────────────────────────────────────────────────

#[test]
fn parse_function_call_no_args() {
    assert_eq!(
        SubjectExpr::parse("app()"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::FunctionCall("app".to_string())),
            args_text: "".to_string(),
        }
    );
}

#[test]
fn parse_function_call_with_args() {
    assert_eq!(
        SubjectExpr::parse("app(User::class)"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::FunctionCall("app".to_string())),
            args_text: "User::class".to_string(),
        }
    );
}

#[test]
fn parse_method_call() {
    assert_eq!(
        SubjectExpr::parse("$this->getUser()"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::MethodCall {
                base: Rc::new(SubjectExpr::This),
                method: "getUser".to_string(),
            }),
            args_text: "".to_string(),
        }
    );
}

#[test]
fn parse_var_method_call() {
    assert_eq!(
        SubjectExpr::parse("$service->process()"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::MethodCall {
                base: Rc::new(SubjectExpr::Variable("$service".to_string())),
                method: "process".to_string(),
            }),
            args_text: "".to_string(),
        }
    );
}

#[test]
fn parse_static_method_call() {
    assert_eq!(
        SubjectExpr::parse("User::find(1)"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::StaticMethodCall {
                class: "User".to_string(),
                method: "find".to_string(),
            }),
            args_text: "1".to_string(),
        }
    );
}

#[test]
fn parse_self_static_method_call() {
    assert_eq!(
        SubjectExpr::parse("self::create()"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::StaticMethodCall {
                class: "self".to_string(),
                method: "create".to_string(),
            }),
            args_text: "".to_string(),
        }
    );
}

#[test]
fn parse_parent_method_call() {
    assert_eq!(
        SubjectExpr::parse("parent::build()"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::StaticMethodCall {
                class: "parent".to_string(),
                method: "build".to_string(),
            }),
            args_text: "".to_string(),
        }
    );
}

#[test]
fn parse_chained_method_call() {
    // $this->getFactory()->create()
    let parsed = SubjectExpr::parse("$this->getFactory()->create()");
    assert_eq!(
        parsed,
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::MethodCall {
                base: Rc::new(SubjectExpr::CallExpr {
                    callee: Rc::new(SubjectExpr::MethodCall {
                        base: Rc::new(SubjectExpr::This),
                        method: "getFactory".to_string(),
                    }),
                    args_text: "".to_string(),
                }),
                method: "create".to_string(),
            }),
            args_text: "".to_string(),
        }
    );
}

#[test]
fn parse_chained_method_then_property() {
    // $this->getFactory()->config
    assert_eq!(
        SubjectExpr::parse("$this->getFactory()->config"),
        SubjectExpr::PropertyChain {
            base: Rc::new(SubjectExpr::CallExpr {
                callee: Rc::new(SubjectExpr::MethodCall {
                    base: Rc::new(SubjectExpr::This),
                    method: "getFactory".to_string(),
                }),
                args_text: "".to_string(),
            }),
            property: "config".to_string(),
        }
    );
}

#[test]
fn parse_static_call_chain_then_property() {
    // BlogAuthor::whereIn(…)->first()->posts
    let parsed = SubjectExpr::parse("BlogAuthor::whereIn('id', [1])->first()->posts");
    assert_eq!(
        parsed,
        SubjectExpr::PropertyChain {
            base: Rc::new(SubjectExpr::CallExpr {
                callee: Rc::new(SubjectExpr::MethodCall {
                    base: Rc::new(SubjectExpr::CallExpr {
                        callee: Rc::new(SubjectExpr::StaticMethodCall {
                            class: "BlogAuthor".to_string(),
                            method: "whereIn".to_string(),
                        }),
                        args_text: "'id', [1]".to_string(),
                    }),
                    method: "first".to_string(),
                }),
                args_text: "".to_string(),
            }),
            property: "posts".to_string(),
        }
    );
}

#[test]
fn parse_nested_call_args() {
    // Environment::get(self::country())
    assert_eq!(
        SubjectExpr::parse("Environment::get(self::country())"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::StaticMethodCall {
                class: "Environment".to_string(),
                method: "get".to_string(),
            }),
            args_text: "self::country()".to_string(),
        }
    );
}

// ── new expressions ─────────────────────────────────────────────────

#[test]
fn parse_new_expression_bare() {
    // `new Builder()` is recognised by the `new` handler before the
    // call-expression handler runs, so it collapses to `NewExpr`.
    assert_eq!(
        SubjectExpr::parse("new Builder()"),
        SubjectExpr::NewExpr {
            class_name: "Builder".to_string(),
        }
    );
}

#[test]
fn parse_new_expression_parenthesized() {
    assert_eq!(
        SubjectExpr::parse("(new Builder())"),
        SubjectExpr::NewExpr {
            class_name: "Builder".to_string(),
        }
    );
}

#[test]
fn parse_new_expression_no_parens() {
    assert_eq!(
        SubjectExpr::parse("(new Builder)"),
        SubjectExpr::NewExpr {
            class_name: "Builder".to_string(),
        }
    );
}

#[test]
fn parse_new_expression_fqn() {
    // The leading `\` marks an explicit global reference, so it survives
    // for the resolver to honour.
    assert_eq!(
        SubjectExpr::parse("(new \\App\\Builder())"),
        SubjectExpr::NewExpr {
            class_name: "\\App\\Builder".to_string(),
        }
    );
}

#[test]
fn parse_new_on_variable_named_class() {
    // `$class` is a variable, not the `class` keyword of an anonymous class.
    assert_eq!(
        SubjectExpr::parse("(new $class())"),
        SubjectExpr::NewExpr {
            class_name: "$class".to_string(),
        }
    );
}

#[test]
fn new_expression_round_trips_through_text() {
    for text in [
        "(new $class)",
        "(new $class)->name()",
        "(new $class('a'))->name",
    ] {
        assert_eq!(SubjectExpr::parse(text).to_subject_text(), text);
    }
}

// ── Variable callable: `$fn()` ──────────────────────────────────────

#[test]
fn parse_variable_call() {
    assert_eq!(
        SubjectExpr::parse("$fn()"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::Variable("$fn".to_string())),
            args_text: "".to_string(),
        }
    );
}

#[test]
fn parse_variable_call_with_args() {
    assert_eq!(
        SubjectExpr::parse("$fn(42, 'hello')"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::Variable("$fn".to_string())),
            args_text: "42, 'hello'".to_string(),
        }
    );
}

// ── Array access ────────────────────────────────────────────────────

#[test]
fn parse_variable_string_key_access() {
    assert_eq!(
        SubjectExpr::parse("$response['items']"),
        SubjectExpr::ArrayAccess {
            base: Rc::new(SubjectExpr::Variable("$response".to_string())),
            segments: vec![BracketSegment::StringKey("items".to_string())],
        }
    );
}

#[test]
fn parse_variable_element_access() {
    assert_eq!(
        SubjectExpr::parse("$list[0]"),
        SubjectExpr::ArrayAccess {
            base: Rc::new(SubjectExpr::Variable("$list".to_string())),
            segments: vec![BracketSegment::IntKey("0".to_string())],
        }
    );
}

#[test]
fn parse_variable_chained_bracket_access() {
    assert_eq!(
        SubjectExpr::parse("$response['items'][0]"),
        SubjectExpr::ArrayAccess {
            base: Rc::new(SubjectExpr::Variable("$response".to_string())),
            segments: vec![
                BracketSegment::StringKey("items".to_string()),
                BracketSegment::IntKey("0".to_string()),
            ],
        }
    );
}

#[test]
fn parse_variable_empty_bracket() {
    assert_eq!(
        SubjectExpr::parse("$arr[]"),
        SubjectExpr::ArrayAccess {
            base: Rc::new(SubjectExpr::Variable("$arr".to_string())),
            segments: vec![BracketSegment::ElementAccess],
        }
    );
}

// ── Inline array literal ────────────────────────────────────────────

#[test]
fn parse_inline_array_literal() {
    assert_eq!(
        SubjectExpr::parse("[Customer::first()][0]"),
        SubjectExpr::InlineArray {
            elements: vec!["Customer::first()".to_string()],
            index_segments: vec![BracketSegment::IntKey("0".to_string())],
        }
    );
}

#[test]
fn parse_inline_array_literal_multiple_elements() {
    assert_eq!(
        SubjectExpr::parse("[$a, $b][0]"),
        SubjectExpr::InlineArray {
            elements: vec!["$a".to_string(), "$b".to_string()],
            index_segments: vec![BracketSegment::IntKey("0".to_string())],
        }
    );
}

#[test]
fn a_comment_in_an_inline_array_is_no_part_of_its_elements() {
    assert_eq!(
        SubjectExpr::parse("[/* one */ $a, $b, // two\n][0]"),
        SubjectExpr::parse("[$a, $b][0]")
    );
}

/// What follows the index is read from the entry, not dropped.
#[test]
fn a_member_access_on_an_inline_array_entry_keeps_its_links() {
    let entry = SubjectExpr::parse("[$a, $b][0]");
    assert_eq!(
        SubjectExpr::parse("[$a, $b][0]->name"),
        SubjectExpr::PropertyChain {
            base: std::rc::Rc::new(entry.clone()),
            property: "name".to_string(),
        }
    );
    assert_eq!(
        SubjectExpr::parse("[$a, $b][0]->name()"),
        SubjectExpr::CallExpr {
            callee: std::rc::Rc::new(SubjectExpr::MethodCall {
                base: std::rc::Rc::new(entry),
                method: "name".to_string(),
            }),
            args_text: String::new(),
        }
    );
}

// ── is_self_like helper ─────────────────────────────────────────────

#[test]
fn is_self_like_keywords() {
    assert!(SubjectExpr::This.is_self_like());
    assert!(SubjectExpr::SelfKw.is_self_like());
    assert!(SubjectExpr::StaticKw.is_self_like());
}

#[test]
fn is_self_like_non_keywords() {
    assert!(!SubjectExpr::Parent.is_self_like());
    assert!(!SubjectExpr::Variable("$x".to_string()).is_self_like());
    assert!(!SubjectExpr::ClassName("User".to_string()).is_self_like());
}

// ── to_subject_text round-trip ──────────────────────────────────────

#[test]
fn round_trip_this() {
    assert_eq!(SubjectExpr::parse("$this").to_subject_text(), "$this");
}

#[test]
fn round_trip_self() {
    assert_eq!(SubjectExpr::parse("self").to_subject_text(), "self");
}

#[test]
fn round_trip_variable() {
    assert_eq!(SubjectExpr::parse("$user").to_subject_text(), "$user");
}

#[test]
fn round_trip_property_chain() {
    assert_eq!(
        SubjectExpr::parse("$this->name").to_subject_text(),
        "$this->name"
    );
}

#[test]
fn round_trip_nested_property_chain() {
    assert_eq!(
        SubjectExpr::parse("$user->address->city").to_subject_text(),
        "$user->address->city"
    );
}

#[test]
fn round_trip_function_call() {
    assert_eq!(SubjectExpr::parse("app()").to_subject_text(), "app()");
}

#[test]
fn round_trip_method_call() {
    assert_eq!(
        SubjectExpr::parse("$this->getUser()").to_subject_text(),
        "$this->getUser()"
    );
}

#[test]
fn round_trip_static_method_call() {
    assert_eq!(
        SubjectExpr::parse("User::find(1)").to_subject_text(),
        "User::find(1)"
    );
}

#[test]
fn round_trip_static_access() {
    assert_eq!(
        SubjectExpr::parse("Status::Active").to_subject_text(),
        "Status::Active"
    );
}

#[test]
fn round_trip_class_name() {
    assert_eq!(SubjectExpr::parse("User").to_subject_text(), "User");
}

#[test]
fn round_trip_chained_call_then_property() {
    assert_eq!(
        SubjectExpr::parse("$this->getFactory()->config").to_subject_text(),
        "$this->getFactory()->config"
    );
}

#[test]
fn round_trip_chained_method_calls() {
    assert_eq!(
        SubjectExpr::parse("$this->getFactory()->create()").to_subject_text(),
        "$this->getFactory()->create()"
    );
}

#[test]
fn round_trip_array_access() {
    // Numeric index `[0]` is parsed as `IntKey` and round-trips
    // preserving the index value so positional shape entries can be
    // addressed downstream.
    assert_eq!(
        SubjectExpr::parse("$response['items'][0]").to_subject_text(),
        "$response['items'][0]"
    );
}

#[test]
fn round_trip_interleaved_bracket_arrow_bracket() {
    assert_eq!(
        SubjectExpr::parse("$results[]->activities[]").to_subject_text(),
        "$results[]->activities[]"
    );
}

#[test]
fn round_trip_triple_interleaved() {
    assert_eq!(
        SubjectExpr::parse("$a[]->b[]->c[]").to_subject_text(),
        "$a[]->b[]->c[]"
    );
}

// ── Whitespace trimming ─────────────────────────────────────────────

#[test]
fn parse_trims_whitespace() {
    assert_eq!(SubjectExpr::parse("  $this  "), SubjectExpr::This);
}

// ── Edge: empty string ──────────────────────────────────────────────

#[test]
fn parse_empty_string() {
    assert_eq!(
        SubjectExpr::parse(""),
        SubjectExpr::ClassName(String::new())
    );
}

// ── Complex chain: static → method → method → property ─────────────

#[test]
fn parse_complex_chain() {
    // ClassName::make()->process()->result
    let parsed = SubjectExpr::parse("ClassName::make()->process()->result");
    assert_eq!(
        parsed,
        SubjectExpr::PropertyChain {
            base: Rc::new(SubjectExpr::CallExpr {
                callee: Rc::new(SubjectExpr::MethodCall {
                    base: Rc::new(SubjectExpr::CallExpr {
                        callee: Rc::new(SubjectExpr::StaticMethodCall {
                            class: "ClassName".to_string(),
                            method: "make".to_string(),
                        }),
                        args_text: "".to_string(),
                    }),
                    method: "process".to_string(),
                }),
                args_text: "".to_string(),
            }),
            property: "result".to_string(),
        }
    );
}

// ── Method call with nested parens in args ──────────────────────────

#[test]
fn parse_call_with_nested_parens_in_args() {
    // app(config('key'))
    let parsed = SubjectExpr::parse("app(config('key'))");
    assert_eq!(
        parsed,
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::FunctionCall("app".to_string())),
            args_text: "config('key')".to_string(),
        }
    );
}

// ── Double-quoted string key in array access ────────────────────────

#[test]
fn parse_double_quoted_array_key() {
    assert_eq!(
        SubjectExpr::parse("$data[\"name\"]"),
        SubjectExpr::ArrayAccess {
            base: Rc::new(SubjectExpr::Variable("$data".to_string())),
            segments: vec![BracketSegment::StringKey("name".to_string())],
        }
    );
}

// ── Call expression as callee base: `app()->make()` ─────────────────

#[test]
fn parse_function_call_then_method() {
    let parsed = SubjectExpr::parse("app()->make()");
    assert_eq!(
        parsed,
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::MethodCall {
                base: Rc::new(SubjectExpr::CallExpr {
                    callee: Rc::new(SubjectExpr::FunctionCall("app".to_string())),
                    args_text: "".to_string(),
                }),
                method: "make".to_string(),
            }),
            args_text: "".to_string(),
        }
    );
}

// ── `$this->prop` call vs property disambiguation ───────────────────

#[test]
fn parse_this_method_vs_property() {
    // `$this->getFactory()` should be a call, not a property chain
    let parsed = SubjectExpr::parse("$this->getFactory()");
    assert!(matches!(parsed, SubjectExpr::CallExpr { .. }));

    // `$this->factory` should be a property chain
    let parsed = SubjectExpr::parse("$this->factory");
    assert!(matches!(parsed, SubjectExpr::PropertyChain { .. }));
}

// ── Static access vs static call disambiguation ─────────────────────

#[test]
fn parse_static_access_vs_call() {
    // `Status::Active` → StaticAccess
    assert!(matches!(
        SubjectExpr::parse("Status::Active"),
        SubjectExpr::StaticAccess { .. }
    ));

    // `User::find(1)` → CallExpr wrapping StaticMethodCall
    assert!(matches!(
        SubjectExpr::parse("User::find(1)"),
        SubjectExpr::CallExpr { .. }
    ));
}

// ── Static call chain with `->` after `::` ─────────────────────────

#[test]
fn parse_static_then_arrow_chain() {
    // `ClassName::make()->config` should be PropertyChain, not StaticAccess
    let parsed = SubjectExpr::parse("ClassName::make()->config");
    assert!(matches!(parsed, SubjectExpr::PropertyChain { .. }));
}

#[test]
fn parse_parenthesized_property_invocation() {
    // `($this->formatter)()->write` — the call target is a parenthesized
    // property access, and the outer `()` invokes it.  The result is then
    // chained via `->write`.
    let parsed = SubjectExpr::parse("($this->formatter)()->write");
    // Top level: PropertyChain { base: CallExpr { … }, property: "write" }
    match &parsed {
        SubjectExpr::PropertyChain { base, property } => {
            assert_eq!(property, "write");
            match base.as_ref() {
                SubjectExpr::CallExpr { callee, args_text } => {
                    assert_eq!(args_text, "");
                    // The callee should be parsed as $this->formatter
                    // (a PropertyChain), NOT as FunctionCall("($this->formatter)")
                    match callee.as_ref() {
                        SubjectExpr::PropertyChain {
                            base: inner_base,
                            property: inner_prop,
                        } => {
                            assert!(matches!(inner_base.as_ref(), SubjectExpr::This));
                            assert_eq!(inner_prop, "formatter");
                        }
                        other => panic!("Expected PropertyChain callee, got: {other:?}"),
                    }
                }
                other => panic!("Expected CallExpr base, got: {other:?}"),
            }
        }
        other => panic!("Expected PropertyChain, got: {other:?}"),
    }
}

#[test]
fn parse_parenthesized_variable_invocation() {
    // `($var)()` — parenthesized variable used as callee.
    let parsed = SubjectExpr::parse("($var)()");
    match &parsed {
        SubjectExpr::CallExpr { callee, args_text } => {
            assert_eq!(args_text, "");
            assert!(
                matches!(callee.as_ref(), SubjectExpr::Variable(v) if v == "$var"),
                "Expected Variable($var), got: {callee:?}"
            );
        }
        other => panic!("Expected CallExpr, got: {other:?}"),
    }
}

// ── Call expression with array access ───────────────────────────────

#[test]
fn parse_instance_method_call_array_access() {
    // `$c->items()[]` — method returning array, indexed inline.
    let parsed = SubjectExpr::parse("$c->items()[]");
    match &parsed {
        SubjectExpr::ArrayAccess { base, segments } => {
            assert!(
                matches!(base.as_ref(), SubjectExpr::CallExpr { .. }),
                "Expected CallExpr base, got: {base:?}"
            );
            assert_eq!(segments.len(), 1);
            assert_eq!(segments[0], BracketSegment::ElementAccess);
        }
        other => panic!("Expected ArrayAccess, got: {other:?}"),
    }
}

#[test]
fn parse_static_method_call_array_access() {
    // `Collection::all()[]` — static method returning array, indexed.
    let parsed = SubjectExpr::parse("Collection::all()[]");
    match &parsed {
        SubjectExpr::ArrayAccess { base, segments } => {
            assert!(
                matches!(base.as_ref(), SubjectExpr::CallExpr { .. }),
                "Expected CallExpr base, got: {base:?}"
            );
            assert_eq!(segments.len(), 1);
            assert_eq!(segments[0], BracketSegment::ElementAccess);
        }
        other => panic!("Expected ArrayAccess, got: {other:?}"),
    }
}

#[test]
fn parse_function_call_array_access() {
    // `getItems()[]` — function returning array, indexed.
    let parsed = SubjectExpr::parse("getItems()[]");
    match &parsed {
        SubjectExpr::ArrayAccess { base, segments } => {
            assert!(
                matches!(base.as_ref(), SubjectExpr::CallExpr { .. }),
                "Expected CallExpr base, got: {base:?}"
            );
            assert_eq!(segments.len(), 1);
            assert_eq!(segments[0], BracketSegment::ElementAccess);
        }
        other => panic!("Expected ArrayAccess, got: {other:?}"),
    }
}

#[test]
fn parse_call_array_access_with_string_key() {
    // `$c->getData()['name']` — method returning array, keyed access.
    let parsed = SubjectExpr::parse("$c->getData()['name']");
    match &parsed {
        SubjectExpr::ArrayAccess { base, segments } => {
            assert!(
                matches!(base.as_ref(), SubjectExpr::CallExpr { .. }),
                "Expected CallExpr base, got: {base:?}"
            );
            assert_eq!(segments.len(), 1);
            assert_eq!(segments[0], BracketSegment::StringKey("name".to_string()));
        }
        other => panic!("Expected ArrayAccess, got: {other:?}"),
    }
}

#[test]
fn parse_interleaved_bracket_arrow_bracket() {
    // `$results[]->activities[]` — array element, then property, then array element.
    // Should parse as ArrayAccess { PropertyChain { ArrayAccess { Variable, [EA] }, "activities" }, [EA] }.
    let parsed = SubjectExpr::parse("$results[]->activities[]");
    match &parsed {
        SubjectExpr::ArrayAccess { base, segments } => {
            assert_eq!(segments.len(), 1);
            assert_eq!(segments[0], BracketSegment::ElementAccess);
            match base.as_ref() {
                SubjectExpr::PropertyChain {
                    base: inner_base,
                    property,
                } => {
                    assert_eq!(property, "activities");
                    match inner_base.as_ref() {
                        SubjectExpr::ArrayAccess {
                            base: var_base,
                            segments: inner_segs,
                        } => {
                            assert_eq!(
                                *var_base.as_ref(),
                                SubjectExpr::Variable("$results".to_string())
                            );
                            assert_eq!(inner_segs.len(), 1);
                            assert_eq!(inner_segs[0], BracketSegment::ElementAccess);
                        }
                        other => panic!("Expected inner ArrayAccess, got: {other:?}"),
                    }
                }
                other => panic!("Expected PropertyChain, got: {other:?}"),
            }
        }
        other => panic!("Expected ArrayAccess, got: {other:?}"),
    }
}

#[test]
fn parse_interleaved_bracket_arrow_no_trailing_bracket() {
    // `$results[]->activities` — array element, then property (no trailing bracket).
    // Should parse as PropertyChain { ArrayAccess { Variable, [EA] }, "activities" }.
    let parsed = SubjectExpr::parse("$results[]->activities");
    match &parsed {
        SubjectExpr::PropertyChain { base, property } => {
            assert_eq!(property, "activities");
            match base.as_ref() {
                SubjectExpr::ArrayAccess {
                    base: var_base,
                    segments,
                } => {
                    assert_eq!(
                        *var_base.as_ref(),
                        SubjectExpr::Variable("$results".to_string())
                    );
                    assert_eq!(segments.len(), 1);
                    assert_eq!(segments[0], BracketSegment::ElementAccess);
                }
                other => panic!("Expected ArrayAccess base, got: {other:?}"),
            }
        }
        other => panic!("Expected PropertyChain, got: {other:?}"),
    }
}

#[test]
fn parse_interleaved_string_key_arrow_bracket() {
    // `$data['items']->name` — string-key access, then property.
    let parsed = SubjectExpr::parse("$data['items']->name");
    match &parsed {
        SubjectExpr::PropertyChain { base, property } => {
            assert_eq!(property, "name");
            match base.as_ref() {
                SubjectExpr::ArrayAccess {
                    base: var_base,
                    segments,
                } => {
                    assert_eq!(
                        *var_base.as_ref(),
                        SubjectExpr::Variable("$data".to_string())
                    );
                    assert_eq!(segments.len(), 1);
                    assert_eq!(segments[0], BracketSegment::StringKey("items".to_string()));
                }
                other => panic!("Expected ArrayAccess base, got: {other:?}"),
            }
        }
        other => panic!("Expected PropertyChain, got: {other:?}"),
    }
}

#[test]
fn parse_triple_interleaved_bracket_arrow() {
    // `$a[]->b[]->c[]` — three levels of interleaved access.
    let parsed = SubjectExpr::parse("$a[]->b[]->c[]");
    match &parsed {
        SubjectExpr::ArrayAccess { base, segments } => {
            assert_eq!(segments.len(), 1);
            assert_eq!(segments[0], BracketSegment::ElementAccess);
            match base.as_ref() {
                SubjectExpr::PropertyChain {
                    base: mid_base,
                    property,
                } => {
                    assert_eq!(property, "c");
                    match mid_base.as_ref() {
                        SubjectExpr::ArrayAccess {
                            base: inner_base,
                            segments: mid_segs,
                        } => {
                            assert_eq!(mid_segs.len(), 1);
                            assert_eq!(mid_segs[0], BracketSegment::ElementAccess);
                            match inner_base.as_ref() {
                                SubjectExpr::PropertyChain {
                                    base: deepest,
                                    property: prop_b,
                                } => {
                                    assert_eq!(prop_b, "b");
                                    match deepest.as_ref() {
                                        SubjectExpr::ArrayAccess {
                                            base: var_base,
                                            segments: deep_segs,
                                        } => {
                                            assert_eq!(
                                                *var_base.as_ref(),
                                                SubjectExpr::Variable("$a".to_string())
                                            );
                                            assert_eq!(deep_segs.len(), 1);
                                            assert_eq!(deep_segs[0], BracketSegment::ElementAccess);
                                        }
                                        other => {
                                            panic!("Expected deepest ArrayAccess, got: {other:?}")
                                        }
                                    }
                                }
                                other => panic!("Expected inner PropertyChain, got: {other:?}"),
                            }
                        }
                        other => panic!("Expected mid ArrayAccess, got: {other:?}"),
                    }
                }
                other => panic!("Expected outer PropertyChain, got: {other:?}"),
            }
        }
        other => panic!("Expected outer ArrayAccess, got: {other:?}"),
    }
}

#[test]
fn parse_this_prop_bracket_arrow_bracket() {
    // `$this->items[]->name` — property chain, bracket, arrow, property.
    let parsed = SubjectExpr::parse("$this->items[]->name");
    match &parsed {
        SubjectExpr::PropertyChain { base, property } => {
            assert_eq!(property, "name");
            match base.as_ref() {
                SubjectExpr::ArrayAccess {
                    base: prop_base,
                    segments,
                } => {
                    assert_eq!(segments.len(), 1);
                    assert_eq!(segments[0], BracketSegment::ElementAccess);
                    match prop_base.as_ref() {
                        SubjectExpr::PropertyChain {
                            base: this_base,
                            property: items_prop,
                        } => {
                            assert_eq!(items_prop, "items");
                            assert_eq!(*this_base.as_ref(), SubjectExpr::This);
                        }
                        other => panic!("Expected PropertyChain for $this->items, got: {other:?}"),
                    }
                }
                other => panic!("Expected ArrayAccess base, got: {other:?}"),
            }
        }
        other => panic!("Expected PropertyChain, got: {other:?}"),
    }
}

// ── Local variable collection (cache-key scope discrimination) ────────

#[test]
fn collect_local_vars_from_arg() {
    // `$this->parse($stmt)` — the receiver is class-relative but the
    // argument is a local variable, so its type governs the result.
    let parsed = SubjectExpr::parse("$this->parse($stmt)");
    let mut vars = Vec::new();
    parsed.collect_scope_paths(&mut vars);
    assert_eq!(vars, vec!["$stmt".to_string()]);
}

#[test]
fn collect_paths_read_by_arguments() {
    // The receiver `$this` is class-relative, but a property passed as an
    // argument holds whatever was last written to it.
    let parsed = SubjectExpr::parse("$this->foo($this->bar)");
    let mut vars = Vec::new();
    parsed.collect_scope_paths(&mut vars);
    assert_eq!(vars, vec!["$this->bar".to_string()]);
}

#[test]
fn collect_local_vars_from_receiver_and_args() {
    // `$q->where($col, $val)` — receiver and both arguments are locals.
    let parsed = SubjectExpr::parse("$q->where($col, $val)");
    let mut vars = Vec::new();
    parsed.collect_scope_paths(&mut vars);
    vars.sort();
    assert_eq!(
        vars,
        vec!["$col".to_string(), "$q".to_string(), "$val".to_string()]
    );
}

#[test]
fn collect_local_vars_none_for_static_call() {
    // `Foo::make(Bar::class)` — no local variables at all.
    let parsed = SubjectExpr::parse("Foo::make(Bar::class)");
    let mut vars = Vec::new();
    parsed.collect_scope_paths(&mut vars);
    assert!(vars.is_empty(), "expected no local vars, got: {vars:?}");
}

#[test]
fn collect_local_vars_nested_call_args() {
    // `$this->outer($this->inner($stmt))` — nested call argument variable.
    let parsed = SubjectExpr::parse("$this->outer($this->inner($stmt))");
    let mut vars = Vec::new();
    parsed.collect_scope_paths(&mut vars);
    assert_eq!(
        vars,
        vec!["$this->inner($stmt)".to_string(), "$stmt".to_string()]
    );
}

#[test]
fn parse_call_on_parenthesized_new() {
    assert_eq!(
        SubjectExpr::parse("(new R())->all()"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::MethodCall {
                base: Rc::new(SubjectExpr::NewExpr {
                    class_name: "R".to_string(),
                }),
                method: "all".to_string(),
            }),
            args_text: String::new(),
        }
    );
}

// ── Quotes and nested brackets ──────────────────────────────────────

#[test]
fn parse_arrow_inside_a_string_key_is_not_a_property_access() {
    assert_eq!(
        SubjectExpr::parse("$a['k->v']"),
        SubjectExpr::ArrayAccess {
            base: Rc::new(SubjectExpr::Variable("$a".to_string())),
            segments: vec![BracketSegment::StringKey("k->v".to_string())],
        }
    );
}

#[test]
fn parse_closing_bracket_inside_a_string_key() {
    assert_eq!(
        SubjectExpr::parse("$data['a]b']"),
        SubjectExpr::ArrayAccess {
            base: Rc::new(SubjectExpr::Variable("$data".to_string())),
            segments: vec![BracketSegment::StringKey("a]b".to_string())],
        }
    );
}

#[test]
fn parse_nested_bracket_index_keeps_the_segments_after_it() {
    assert_eq!(
        SubjectExpr::parse("$a[$b['x']]['y']"),
        SubjectExpr::ArrayAccess {
            base: Rc::new(SubjectExpr::Variable("$a".to_string())),
            segments: vec![
                BracketSegment::ElementAccess,
                BracketSegment::StringKey("y".to_string()),
            ],
        }
    );
}

#[test]
fn parse_inline_array_element_with_a_comma_in_a_string() {
    assert_eq!(
        SubjectExpr::parse("['a,b', 'c'][0]"),
        SubjectExpr::InlineArray {
            elements: vec!["'a,b'".to_string(), "'c'".to_string()],
            index_segments: vec![BracketSegment::IntKey("0".to_string())],
        }
    );
}

#[test]
fn parse_call_whose_argument_is_a_parenthesis_in_a_string() {
    assert_eq!(
        SubjectExpr::parse("foo(')')"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::FunctionCall("foo".to_string())),
            args_text: "')'".to_string(),
        }
    );
}

#[test]
fn parse_call_array_access_with_brackets_in_a_string_argument() {
    assert_eq!(
        SubjectExpr::parse("get(')[')[0]"),
        SubjectExpr::ArrayAccess {
            base: Rc::new(SubjectExpr::CallExpr {
                callee: Rc::new(SubjectExpr::FunctionCall("get".to_string())),
                args_text: "')['".to_string(),
            }),
            segments: vec![BracketSegment::IntKey("0".to_string())],
        }
    );
}

#[test]
fn parse_invoked_closure_literal_round_trips() {
    for text in [
        "(fn(int $x): User => new User())(1)",
        "(function(): User { return $r->find(); })()",
    ] {
        let parsed = SubjectExpr::parse(text);
        assert!(
            matches!(
                &parsed,
                SubjectExpr::CallExpr { callee, .. }
                    if matches!(callee.as_ref(), SubjectExpr::Closure(_))
            ),
            "{text} should parse as an invoked closure, got {parsed:?}",
        );
        assert_eq!(parsed.to_subject_text(), text);
    }
}

#[test]
fn parse_dql_association_path() {
    assert_eq!(
        SubjectExpr::parse("\\App\\User.team.owner"),
        SubjectExpr::DqlAssociation {
            base: Rc::new(SubjectExpr::DqlAssociation {
                base: Rc::new(SubjectExpr::ClassName("\\App\\User".to_string())),
                association: "team".to_string(),
            }),
            association: "owner".to_string(),
        }
    );
    assert_eq!(
        SubjectExpr::parse("$this.team").to_subject_text(),
        "$this.team"
    );
    assert_eq!(
        SubjectExpr::parse("$em->getRepository(User::class).team").to_subject_text(),
        "$em->getRepository(User::class).team"
    );
    // A `.` inside a call's arguments is no path.
    assert!(matches!(
        SubjectExpr::parse("$x->find('a.b')"),
        SubjectExpr::CallExpr { .. }
    ));
}

#[test]
fn parse_dql_builder_alias() {
    assert_eq!(
        SubjectExpr::parse("e@$qb"),
        SubjectExpr::DqlBuilderAlias {
            base: Rc::new(SubjectExpr::Variable("$qb".to_string())),
            alias: "e".to_string(),
        }
    );
    let joined = SubjectExpr::parse("e@$this->users().team");
    assert!(
        matches!(&joined, SubjectExpr::DqlAssociation { base, association }
            if association == "team"
                && matches!(base.as_ref(), SubjectExpr::DqlBuilderAlias { alias, .. } if alias == "e")),
        "{joined:?}"
    );
    assert_eq!(joined.to_subject_text(), "e@$this->users().team");
    // An `@` inside a call's arguments is no builder variable.
    assert!(matches!(
        SubjectExpr::parse("$x->find('a@b')"),
        SubjectExpr::CallExpr { .. }
    ));
}

#[test]
fn parse_call_array_access_followed_by_more_links() {
    // The brackets after `items()` are not the subject's last ones, so the
    // call they index is reached through the property chain after them.
    let parsed = SubjectExpr::parse("$c->items()[0]->name[1]");
    assert_eq!(parsed.to_subject_text(), "$c->items()[0]->name[1]");
    let SubjectExpr::ArrayAccess { base, segments } = &parsed else {
        panic!("expected an element of `name`, got {parsed:?}");
    };
    assert_eq!(segments, &[BracketSegment::IntKey("1".to_string())]);
    assert!(
        matches!(base.as_ref(), SubjectExpr::PropertyChain { property, .. } if property == "name"),
        "{base:?}"
    );
}

#[test]
fn parse_generated_length_chain() {
    // A frame per link would exhaust the test thread's stack long before
    // this length, which generated fluent code reaches.
    const LINKS: usize = 20_000;
    let mut text = String::from("$start");
    for i in 0..LINKS {
        text.push_str(match i % 3 {
            0 => "->next()",
            1 => "->items()[0]",
            _ => "->prop",
        });
    }
    let parsed = SubjectExpr::parse(&text);

    // Walked by hand: the derived `PartialEq` and `Debug` recurse.
    let mut node = &parsed;
    let mut calls = 0;
    loop {
        node = match node {
            SubjectExpr::CallExpr { callee, .. } => {
                calls += 1;
                callee
            }
            SubjectExpr::MethodCall { base, .. }
            | SubjectExpr::PropertyChain { base, .. }
            | SubjectExpr::ArrayAccess { base, .. } => base,
            SubjectExpr::Variable(name) => {
                assert_eq!(name, "$start");
                break;
            }
            _ => panic!("unexpected link in a generated chain"),
        };
    }
    assert_eq!(calls, LINKS.div_ceil(3) + (LINKS + 1) / 3);
    assert_eq!(parsed.to_subject_text(), text);
}

// ── Shared parsing ──────────────────────────────────────────────────

/// Parse `text` with [`parse_shared`], taking the parses in `known` (by
/// text) and recording every text it reports there.  Returns the parse and
/// the texts reported, innermost first.
fn parse_remembering<'a>(
    text: &'a str,
    known: &mut Vec<(&'a str, Rc<SubjectExpr>)>,
) -> (Rc<SubjectExpr>, Vec<&'a str>) {
    let mut reported = Vec::new();
    let mut found = Vec::new();
    let parsed = parse_shared(
        text,
        &mut |inner| {
            known
                .iter()
                .find(|(seen, _)| *seen == inner)
                .map(|(_, parsed)| Rc::clone(parsed))
        },
        &mut |inner, parsed| {
            reported.push(inner);
            found.push((inner, Rc::clone(parsed)));
        },
    );
    known.extend(found);
    (parsed, reported)
}

#[test]
fn parse_shared_matches_parse() {
    for text in [
        "$this",
        "$var",
        "$this->repo->find($id)->owner",
        "$a?->b()->c",
        "Foo::make()->items()[0]->name",
        "$this->cache['k']->value",
        "($this->formatter)($x)",
        "new Decimal($x)->toFixed(2)",
        "(new Foo())->bar()->baz",
        "u.profile",
        "u@$this->createQueryBuilder('u')->join('u.profile', 'p')",
        "Status::Active",
        "$cls::make()",
        "[$a, $b][0]->name",
    ] {
        let (parsed, reported) = parse_remembering(text, &mut Vec::new());
        assert_eq!(*parsed, SubjectExpr::parse(text), "{text}");
        assert_eq!(reported.last(), Some(&text), "{text}");
    }
}

#[test]
fn parse_shared_reuses_a_known_receiver() {
    let chain = "$start->a()->b($x)->c->d()";
    let receiver = &chain[..chain.rfind("->").unwrap()];
    let mut known = Vec::new();
    let (inner, reported) = parse_remembering(receiver, &mut known);
    assert_eq!(
        reported,
        ["$start", "$start->a()", "$start->a()->b($x)", receiver]
    );

    let (outer, reported) = parse_remembering(chain, &mut known);
    assert_eq!(*outer, SubjectExpr::parse(chain));
    // Only the new link is parsed; the receiver is the parse made before.
    assert_eq!(reported, [chain]);
    let SubjectExpr::CallExpr { callee, .. } = outer.as_ref() else {
        panic!("a call")
    };
    let SubjectExpr::MethodCall { base, .. } = callee.as_ref() else {
        panic!("a method call")
    };
    assert!(Rc::ptr_eq(base, &inner));
}

#[test]
fn dropping_a_shared_chain_keeps_the_shared_part() {
    let chain = "$start->a()->b()";
    let mut known = Vec::new();
    let (inner, _) = parse_remembering("$start->a()", &mut known);
    let (outer, _) = parse_remembering(chain, &mut known);
    drop(outer);
    known.clear();
    assert_eq!(inner.to_subject_text(), "$start->a()");
}

#[test]
fn constructor_arguments_survive_a_round_trip() {
    for text in [
        "(new Box(new Post()))",
        "(new Box($a->b, 'x) -> y'))->get()->title",
        "(new Box(Foo::class))->get()",
        "((new Action()))($x)",
        "((new Action(1)))($x)->id",
    ] {
        assert_eq!(SubjectExpr::parse(text).to_subject_text(), text);
    }
    assert_eq!(
        SubjectExpr::parse("(new Box(1))"),
        SubjectExpr::parse("new Box(1)")
    );
    assert_eq!(
        SubjectExpr::parse("(new Box(Foo::class))::LIMIT"),
        SubjectExpr::StaticAccess {
            class: "(new Box(Foo::class))".to_string(),
            member: "LIMIT".to_string(),
        }
    );
}

/// `(new Action())($x)` calls the object, `new Action($x)` builds it.
#[test]
fn invoking_a_new_object_is_not_its_constructor_call() {
    let invoked = SubjectExpr::parse("(new Action())($x)");
    assert_eq!(invoked.built_class(), None);
    assert_eq!(
        SubjectExpr::parse("new Action($x)").built_class(),
        Some("Action")
    );
}

#[test]
fn invoked_static_property_keeps_its_parentheses() {
    let parsed = SubjectExpr::parse("(self::$make)()");
    assert_eq!(
        parsed,
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::StaticAccess {
                class: "self".to_string(),
                member: "$make".to_string(),
            }),
            args_text: String::new(),
        }
    );
    assert_eq!(parsed.to_subject_text(), "(self::$make)()");
}

#[test]
fn static_member_of_a_class_held_in_a_property() {
    assert_eq!(
        SubjectExpr::parse("self::$cls::LIMIT"),
        SubjectExpr::StaticAccess {
            class: "self::$cls".to_string(),
            member: "LIMIT".to_string(),
        }
    );
    assert_eq!(
        SubjectExpr::parse("$this->cls::make()"),
        SubjectExpr::CallExpr {
            callee: Rc::new(SubjectExpr::StaticMethodCall {
                class: "$this->cls".to_string(),
                method: "make".to_string(),
            }),
            args_text: String::new(),
        }
    );
}

#[test]
fn parenthesized_operator_round_trips() {
    for (text, operation) in [
        ("($net * 2)", "$net * 2"),
        ("(-$net)", "-$net"),
        ("((object) $foo)", "(object) $foo"),
        ("($a['x'] . 'b')", "$a['x'] . 'b'"),
        ("($a ?? $b)", "$a ?? $b"),
        ("($a?->b ? $a : new B($c))", "$a?->b ? $a : new B($c)"),
        ("($a ?: $b)", "$a ?: $b"),
        ("(new A($c) ?: $b)", "new A($c) ?: $b"),
        (
            "(match ($a) { 1, 2 => $b->c, default => $d })",
            "match ($a) { 1, 2 => $b->c, default => $d }",
        ),
        (
            "(new class {/*__anonymous@12*/})",
            "new class {/*__anonymous@12*/}",
        ),
    ] {
        let parsed = SubjectExpr::parse(text);
        assert_eq!(parsed, SubjectExpr::Operator(operation.to_string()));
        assert_eq!(parsed.to_subject_text(), text);

        for suffix in ["->foo", "->foo($x)", "['k']", "($x)"] {
            let link = format!("{text}{suffix}");
            let parsed = SubjectExpr::parse(&link);
            assert_eq!(parsed.to_subject_text(), link);
            let base = match &parsed {
                SubjectExpr::PropertyChain { base, .. } | SubjectExpr::ArrayAccess { base, .. } => {
                    base
                }
                SubjectExpr::CallExpr { callee, .. } => match callee.as_ref() {
                    SubjectExpr::MethodCall { base, .. } => base,
                    _ => callee,
                },
                other => panic!("{link}: {other:?}"),
            };
            assert_eq!(**base, SubjectExpr::Operator(operation.to_string()));
        }
    }
}

#[test]
fn a_parenthesized_operand_is_not_an_operator() {
    for text in ["(new Foo($a . $b))", "($a->b)()", "($a[$i - 1])()"] {
        let mut node = SubjectExpr::parse(text);
        while let SubjectExpr::CallExpr { callee, .. } = &node {
            node = callee.as_ref().clone();
        }
        assert!(!matches!(node, SubjectExpr::Operator(_)), "{text}");
    }
}
