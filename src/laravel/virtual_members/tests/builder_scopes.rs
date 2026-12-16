//! Scope methods put on a model's query builder.

use super::*;

#[test]
fn builder_scope_injection_respects_declared_methods_and_macros() {
    let mut model = make_class("App\\Models\\Post");
    model.parent_class = Some(atom(ELOQUENT_MODEL_FQN));
    model.methods.push(Arc::new(make_method(
        "scopePublished",
        Some(ELOQUENT_BUILDER_FQN),
    )));
    let loader = |fqn: Fqn<'_>| match fqn.as_str() {
        "App\\Models\\Post" => Some(Arc::new(model.clone())),
        ELOQUENT_MODEL_FQN => Some(Arc::new(make_class(ELOQUENT_MODEL_FQN))),
        _ => None,
    };
    for (is_virtual, is_macro, is_static, expected) in [
        (false, false, false, "int"),
        (true, true, false, "int"),
        (
            true,
            false,
            false,
            "Illuminate\\Database\\Eloquent\\Builder<App\\Models\\Post>",
        ),
        (
            true,
            false,
            true,
            "Illuminate\\Database\\Eloquent\\Builder<App\\Models\\Post>",
        ),
    ] {
        let mut builder = make_class(ELOQUENT_BUILDER_FQN);
        let raw = builder.clone();
        let mut method = make_method("PUBLISHED", Some("int"));
        method.is_virtual = is_virtual;
        method.is_macro = is_macro;
        method.is_static = is_static;
        builder.methods.push(Arc::new(method));
        super::builder_injection::try_inject_builder_scopes(
            &mut builder,
            &raw,
            ELOQUENT_BUILDER_FQN,
            &[PhpType::named(model.fqn())],
            &loader,
        );
        let instance = builder
            .methods
            .iter()
            .find(|m| !m.is_static && m.name.eq_ignore_ascii_case("published"))
            .unwrap();
        assert_eq!(instance.return_type_str().as_deref(), Some(expected));
        assert!(!instance.is_static);
    }
}

#[test]
fn builder_scope_returns_empty_when_model_not_found() {
    let methods = build_scope_methods_for_builder("App\\Models\\Missing", &no_loader);
    assert!(methods.is_empty());
}

#[test]
fn builder_scope_returns_empty_for_non_model() {
    let loader = |name: Fqn<'_>| -> Option<Arc<ClassInfo>> {
        let name = name.as_str();
        if name == "App\\Models\\Plain" {
            Some(Arc::new(make_class("App\\Models\\Plain")))
        } else {
            None
        }
    };
    let methods = build_scope_methods_for_builder("App\\Models\\Plain", &loader);
    assert!(methods.is_empty());
}

#[test]
fn builder_scope_extracts_scope_methods_as_instance() {
    let mut model = make_class("App\\Models\\User");
    model.parent_class = Some(atom(ELOQUENT_MODEL_FQN));
    model
        .methods
        .push(Arc::new(make_method("scopeActive", Some("void"))));
    model
        .methods
        .push(Arc::new(make_method("scopeVerified", Some("void"))));
    model
        .methods
        .push(Arc::new(make_method("getName", Some("string"))));

    let loader = |name: Fqn<'_>| -> Option<Arc<ClassInfo>> {
        let name = name.as_str();
        if name == "App\\Models\\User" {
            Some(Arc::new(model.clone()))
        } else if name == ELOQUENT_MODEL_FQN {
            Some(Arc::new(make_class(ELOQUENT_MODEL_FQN)))
        } else {
            None
        }
    };

    let methods = build_scope_methods_for_builder("App\\Models\\User", &loader);
    let names: Vec<&str> = methods.iter().map(|m| m.name.as_str()).collect();

    assert!(
        names.contains(&"active"),
        "should contain active, got: {names:?}"
    );
    assert!(
        names.contains(&"verified"),
        "should contain verified, got: {names:?}"
    );
    assert!(
        !names.contains(&"getName"),
        "should not contain non-scope getName, got: {names:?}"
    );
    // All should be instance methods
    assert!(methods.iter().all(|m| !m.is_static));
}

#[test]
fn builder_scope_substitutes_static_in_return_type() {
    let mut model = make_class("App\\Models\\Brand");
    model.parent_class = Some(atom(ELOQUENT_MODEL_FQN));
    // Default scope return type contains `static`
    model
        .methods
        .push(Arc::new(make_method("scopePopular", Some("void"))));

    let loader = |name: Fqn<'_>| -> Option<Arc<ClassInfo>> {
        let name = name.as_str();
        if name == "App\\Models\\Brand" {
            Some(Arc::new(model.clone()))
        } else if name == ELOQUENT_MODEL_FQN {
            Some(Arc::new(make_class(ELOQUENT_MODEL_FQN)))
        } else {
            None
        }
    };

    let methods = build_scope_methods_for_builder("App\\Models\\Brand", &loader);
    assert_eq!(methods.len(), 1);
    let popular = &methods[0];
    assert_eq!(popular.name, "popular");
    // The default return type `\...\Builder<static>` should have
    // `static` substituted with the concrete model name.
    let ret_str = popular.return_type_str();
    let ret = ret_str.as_deref().unwrap();
    assert!(
        ret.contains("App\\Models\\Brand"),
        "return type should contain model name, got: {ret}"
    );
    assert!(
        !ret.contains("static"),
        "return type should not contain 'static', got: {ret}"
    );
}

#[test]
fn builder_scope_strips_query_parameter() {
    let mut model = make_class("App\\Models\\Task");
    model.parent_class = Some(atom(ELOQUENT_MODEL_FQN));
    model.methods.push(Arc::new(make_method_with_params(
        "scopeOfType",
        Some("void"),
        vec![
            make_param("$query", Some("Builder"), true),
            make_param("$type", Some("string"), true),
        ],
    )));

    let loader = |name: Fqn<'_>| -> Option<Arc<ClassInfo>> {
        let name = name.as_str();
        if name == "App\\Models\\Task" {
            Some(Arc::new(model.clone()))
        } else if name == ELOQUENT_MODEL_FQN {
            Some(Arc::new(make_class(ELOQUENT_MODEL_FQN)))
        } else {
            None
        }
    };

    let methods = build_scope_methods_for_builder("App\\Models\\Task", &loader);
    assert_eq!(methods.len(), 1);
    let of_type = &methods[0];
    assert_eq!(of_type.name, "ofType");
    // $query should be stripped, only $type remains
    assert_eq!(of_type.parameters.len(), 1);
    assert_eq!(of_type.parameters[0].name, "$type");
}

#[test]
fn builder_scope_with_custom_return_type() {
    let mut model = make_class("App\\Models\\Post");
    model.parent_class = Some(atom(ELOQUENT_MODEL_FQN));
    model.methods.push(Arc::new(make_method(
        "scopeDraft",
        Some("\\Illuminate\\Database\\Eloquent\\Builder<static>"),
    )));

    let loader = |name: Fqn<'_>| -> Option<Arc<ClassInfo>> {
        let name = name.as_str();
        if name == "App\\Models\\Post" {
            Some(Arc::new(model.clone()))
        } else if name == ELOQUENT_MODEL_FQN {
            Some(Arc::new(make_class(ELOQUENT_MODEL_FQN)))
        } else {
            None
        }
    };

    let methods = build_scope_methods_for_builder("App\\Models\\Post", &loader);
    assert_eq!(methods.len(), 1);
    let draft = &methods[0];
    assert_eq!(draft.name, "draft");
    let ret_str = draft.return_type_str();
    let ret = ret_str.as_deref().unwrap();
    assert_eq!(
        ret,
        "\\Illuminate\\Database\\Eloquent\\Builder<App\\Models\\Post>"
    );
}

#[test]
fn builder_scope_preserves_deprecated() {
    let mut model = make_class("App\\Models\\Item");
    model.parent_class = Some(atom(ELOQUENT_MODEL_FQN));
    let mut scope = make_method("scopeOld", Some("void"));
    scope.extras_mut().deprecation_message = Some("Use scopeNew() instead".into());
    model.methods.push(Arc::new(scope));

    let loader = |name: Fqn<'_>| -> Option<Arc<ClassInfo>> {
        let name = name.as_str();
        if name == "App\\Models\\Item" {
            Some(Arc::new(model.clone()))
        } else if name == ELOQUENT_MODEL_FQN {
            Some(Arc::new(make_class(ELOQUENT_MODEL_FQN)))
        } else {
            None
        }
    };

    let methods = build_scope_methods_for_builder("App\\Models\\Item", &loader);
    assert_eq!(methods.len(), 1);
    assert!(methods[0].deprecation_message().is_some());
}
