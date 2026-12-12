use crate::atom::atom;
use std::sync::Arc;

use crate::php_type::PhpType;
use crate::test_fixtures::make_class;
use crate::types::MethodInfo;
use crate::virtual_members::laravel::ELOQUENT_BUILDER_FQN;

use super::{CONDITIONABLE_FQN, STORAGE_FACADE_FQN, apply_laravel_patches};

/// Create a method with a parsed `PhpType` return type.
///
/// Uses `MethodInfo::virtual_method` as the base and replaces the
/// return type with the given `PhpType` value.
fn make_method_typed(name: &str, return_type: Option<PhpType>) -> MethodInfo {
    MethodInfo {
        return_type,
        ..MethodInfo::virtual_method(name, None)
    }
}

// ─── Conditionable when/unless patch ────────────────────────────────────────

#[test]
fn conditionable_when_union_with_template_becomes_this() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::union(vec![
        PhpType::named(atom("$this")),
        PhpType::named(atom("TWhenReturnType")),
    ]);
    class.methods = vec![Arc::new(make_method_typed("when", Some(return_type)))].into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        "$this"
    );
}

#[test]
fn conditionable_unless_union_with_template_becomes_this() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::union(vec![
        PhpType::named(atom("$this")),
        PhpType::named(atom("TUnlessReturnType")),
    ]);
    class.methods = vec![Arc::new(make_method_typed("unless", Some(return_type)))].into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        "$this"
    );
}

#[test]
fn conditionable_bare_template_return_becomes_this() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::named(atom("TWhenReturnType"));
    class.methods = vec![Arc::new(make_method_typed("when", Some(return_type)))].into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        "$this"
    );
}

#[test]
fn conditionable_static_union_with_template_becomes_this() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::union(vec![
        PhpType::static_(),
        PhpType::named(atom("TWhenReturnType")),
    ]);
    class.methods = vec![Arc::new(make_method_typed("when", Some(return_type)))].into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        "$this"
    );
}

#[test]
fn conditionable_self_return_is_not_patched() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::named(atom("$this"));
    class.methods = vec![Arc::new(make_method_typed("when", Some(return_type)))].into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        "$this",
        "Already $this should not be changed"
    );
}

#[test]
fn conditionable_static_return_is_not_patched() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::static_();
    class.methods = vec![Arc::new(make_method_typed("when", Some(return_type)))].into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        "static",
        "static-only return should not be changed"
    );
}

#[test]
fn conditionable_no_return_type_is_not_patched() {
    let mut class = make_class(CONDITIONABLE_FQN);
    class.methods = vec![Arc::new(make_method_typed("when", None))].into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert!(
        class.methods.iter().next().unwrap().return_type.is_none(),
        "when with no return type should remain None"
    );
}

#[test]
fn conditionable_other_method_is_not_patched() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::union(vec![
        PhpType::named(atom("$this")),
        PhpType::named(atom("TWhenReturnType")),
    ]);
    class.methods = vec![Arc::new(make_method_typed(
        "doSomething",
        Some(return_type.clone()),
    ))]
    .into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        return_type.to_string(),
        "Non-when/unless methods should not be patched"
    );
}

// ─── Conditionable patch applied via trait usage ────────────────────────────

#[test]
fn class_using_conditionable_trait_gets_when_patched() {
    let mut class = make_class("App\\Services\\Pipeline");
    class.used_traits = vec![atom(CONDITIONABLE_FQN)];
    let return_type = PhpType::union(vec![
        PhpType::named(atom("$this")),
        PhpType::named(atom("TWhenReturnType")),
    ]);
    class.methods = vec![Arc::new(make_method_typed("when", Some(return_type)))].into();

    apply_laravel_patches(&mut class, "App\\Services\\Pipeline");

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        "$this"
    );
}

#[test]
fn class_using_conditionable_short_name_gets_patched() {
    let mut class = make_class("App\\Services\\Pipeline");
    class.used_traits = vec![atom("Conditionable")];
    let return_type = PhpType::union(vec![
        PhpType::named(atom("$this")),
        PhpType::named(atom("TWhenReturnType")),
    ]);
    class.methods = vec![Arc::new(make_method_typed("when", Some(return_type)))].into();

    apply_laravel_patches(&mut class, "App\\Services\\Pipeline");

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        "$this"
    );
}

#[test]
fn class_without_conditionable_is_not_patched() {
    let mut class = make_class("App\\Services\\Pipeline");
    class.used_traits = vec![atom("SomeTrait")];
    let return_type = PhpType::union(vec![
        PhpType::named(atom("$this")),
        PhpType::named(atom("TWhenReturnType")),
    ]);
    class.methods = vec![Arc::new(make_method_typed(
        "when",
        Some(return_type.clone()),
    ))]
    .into();

    apply_laravel_patches(&mut class, "App\\Services\\Pipeline");

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        return_type.to_string(),
        "Non-Conditionable classes should not be patched"
    );
}

// ─── Builder gets the Conditionable patch ───────────────────────────────────

#[test]
fn builder_gets_when_patches() {
    let mut class = make_class(ELOQUENT_BUILDER_FQN);
    class.methods = vec![
        Arc::new(make_method_typed(
            "when",
            Some(PhpType::union(vec![
                PhpType::named(atom("$this")),
                PhpType::named(atom("TWhenReturnType")),
            ])),
        )),
        Arc::new(make_method_typed(
            "unless",
            Some(PhpType::union(vec![
                PhpType::named(atom("$this")),
                PhpType::named(atom("TUnlessReturnType")),
            ])),
        )),
    ]
    .into();

    apply_laravel_patches(&mut class, ELOQUENT_BUILDER_FQN);

    let methods: Vec<_> = class.methods.iter().collect();
    assert_eq!(
        methods[0].return_type.as_ref().unwrap().to_string(),
        "$this"
    );
    assert_eq!(
        methods[1].return_type.as_ref().unwrap().to_string(),
        "$this"
    );
}

// ─── Template param heuristic edge cases ────────────────────────────────────

#[test]
fn union_with_null_and_template_is_patched() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::union(vec![
        PhpType::named(atom("$this")),
        PhpType::null(),
        PhpType::named(atom("TWhenReturnType")),
    ]);
    class.methods = vec![Arc::new(make_method_typed("when", Some(return_type)))].into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        "$this"
    );
}

#[test]
fn union_of_only_self_types_is_not_patched() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::union(vec![PhpType::named(atom("$this")), PhpType::static_()]);
    class.methods = vec![Arc::new(make_method_typed(
        "when",
        Some(return_type.clone()),
    ))]
    .into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        return_type.to_string(),
        "Union of self-like types should not be patched"
    );
}

#[test]
fn fqn_in_return_type_is_not_treated_as_template() {
    let mut class = make_class(CONDITIONABLE_FQN);
    let return_type = PhpType::union(vec![
        PhpType::named(atom("$this")),
        PhpType::named(atom("App\\Models\\User")),
    ]);
    class.methods = vec![Arc::new(make_method_typed(
        "when",
        Some(return_type.clone()),
    ))]
    .into();

    apply_laravel_patches(&mut class, CONDITIONABLE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        return_type.to_string(),
        "FQN types should not trigger the template heuristic"
    );
}

// ─── Storage fake return type patch ─────────────────────────────────────────

#[test]
fn storage_fake_contract_becomes_adapter() {
    let mut class = make_class(STORAGE_FACADE_FQN);
    class.methods = vec![
        Arc::new(make_method_typed(
            "fake",
            Some(PhpType::named(atom(
                "Illuminate\\Contracts\\Filesystem\\Filesystem",
            ))),
        )),
        Arc::new(make_method_typed(
            "persistentFake",
            Some(PhpType::named(atom(
                "\\Illuminate\\Contracts\\Filesystem\\Filesystem",
            ))),
        )),
    ]
    .into();

    apply_laravel_patches(&mut class, STORAGE_FACADE_FQN);

    let methods: Vec<_> = class.methods.iter().collect();
    assert_eq!(
        methods[0].return_type.as_ref().unwrap().to_string(),
        "Illuminate\\Filesystem\\FilesystemAdapter",
    );
    assert_eq!(
        methods[1].return_type.as_ref().unwrap().to_string(),
        "Illuminate\\Filesystem\\FilesystemAdapter",
        "a leading-backslash contract FQN should also be corrected",
    );
}

#[test]
fn storage_fake_non_contract_return_is_not_patched() {
    let mut class = make_class(STORAGE_FACADE_FQN);
    let original = PhpType::named(atom("Illuminate\\Filesystem\\FilesystemAdapter"));
    class.methods = vec![Arc::new(make_method_typed("fake", Some(original.clone())))].into();

    apply_laravel_patches(&mut class, STORAGE_FACADE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        original.to_string(),
        "a return type that is already the adapter should be left untouched",
    );
}

#[test]
fn storage_other_method_is_not_patched() {
    let mut class = make_class(STORAGE_FACADE_FQN);
    let original = PhpType::named(atom("Illuminate\\Contracts\\Filesystem\\Filesystem"));
    class.methods = vec![Arc::new(make_method_typed("disk", Some(original.clone())))].into();

    apply_laravel_patches(&mut class, STORAGE_FACADE_FQN);

    assert_eq!(
        class
            .methods
            .iter()
            .next()
            .unwrap()
            .return_type
            .as_ref()
            .unwrap()
            .to_string(),
        original.to_string(),
        "disk() honestly returns the contract and must not be patched",
    );
}

// ─── Testing mock() / partialMock() / spy() generics ────────────────────────

/// Build a framework testing helper: `mock($abstract)` declared as
/// returning the bare `Mockery\MockInterface` contract.
///
/// This is a real declared trait method (`is_virtual == false`), like
/// the framework's `InteractsWithContainer::mock()`, not a `@method`
/// tag.
fn make_testing_mock(name: &str) -> MethodInfo {
    MethodInfo {
        return_type: Some(PhpType::named(atom("Mockery\\MockInterface"))),
        parameters: vec![
            crate::test_fixtures::make_param("$abstract", Some("string"), true),
            crate::test_fixtures::make_param("$mock", Some("\\Closure|null"), false),
        ]
        .into(),
        is_virtual: false,
        ..MethodInfo::virtual_method(name, None)
    }
}

#[test]
fn testing_mock_helpers_become_generic() {
    // Any test class inherits these from the framework base TestCase, so
    // the patch runs regardless of the class FQN.
    let mut class = make_class("Tests\\Feature\\ExampleTest");
    class.methods = vec![
        Arc::new(make_testing_mock("mock")),
        Arc::new(make_testing_mock("partialMock")),
        Arc::new(make_testing_mock("spy")),
    ]
    .into();

    apply_laravel_patches(&mut class, "Tests\\Feature\\ExampleTest");

    for method in class.methods.iter() {
        assert_eq!(
            method.return_type.as_ref().unwrap().to_string(),
            "Mockery\\MockInterface&TMock",
            "{} should return the mock intersection",
            method.name
        );
        assert_eq!(
            method.template_params(),
            vec![atom("TMock")],
            "{} should declare the TMock template",
            method.name
        );
        assert_eq!(
            method.template_bindings(),
            vec![(atom("TMock"), atom("$abstract"))],
            "{} should bind TMock from $abstract",
            method.name
        );
        let abstract_param = method
            .parameters
            .iter()
            .find(|p| p.name.as_str() == "$abstract")
            .unwrap();
        assert_eq!(
            abstract_param.type_hint.as_ref().unwrap().to_string(),
            "class-string<TMock>|TMock",
            "{} should retype $abstract to bind the template",
            method.name
        );
    }
}

#[test]
fn testing_mock_helper_with_concrete_return_is_untouched() {
    // A hand-written override that already carries the mocked class must
    // not be rewritten.
    let concrete = PhpType::intersection(vec![
        PhpType::named(atom("App\\Contracts\\Storage")),
        PhpType::named(atom("Mockery\\MockInterface")),
    ]);
    let mut class = make_class("Tests\\Feature\\ExampleTest");
    class.methods = vec![Arc::new(MethodInfo {
        return_type: Some(concrete.clone()),
        parameters: vec![crate::test_fixtures::make_param(
            "$abstract",
            Some("string"),
            true,
        )]
        .into(),
        ..MethodInfo::virtual_method("mock", None)
    })]
    .into();

    apply_laravel_patches(&mut class, "Tests\\Feature\\ExampleTest");

    let method = class.methods.iter().next().unwrap();
    assert_eq!(
        method.return_type.as_ref().unwrap().to_string(),
        concrete.to_string(),
        "a method that already returns the intersection is left as-is"
    );
    assert!(method.template_params().is_empty());
}
