//! One embedded stub file is reached by several lookups: a class, a
//! function, and a constant it declares each load it under a URI of their
//! own.  `ARRAY_FILTER_USE_BOTH` lives in the stub chunk that declares
//! `array_map`, and `JSON_THROW_ON_ERROR` in the one that declares
//! `JsonSerializable`.  Whichever lookup runs first, what the others
//! loaded must survive it: `array_map` keeps the `@template TValue` its
//! stub patch gives it, and a class stays resolved against the declaration
//! its own lookup published.  Which lookup runs first depends on file
//! analysis order, so a breakage here is nondeterministic in
//! full-project runs.

use crate::Backend;

#[test]
fn constant_lookup_before_function_lookup_keeps_stub_patches() {
    let backend = Backend::new_test_with_full_stubs();

    assert!(
        backend
            .lookup_global_constant("ARRAY_FILTER_USE_BOTH")
            .is_some(),
        "ARRAY_FILTER_USE_BOTH must resolve from the embedded stubs"
    );

    let fi = backend
        .find_or_load_function(&["array_map"])
        .expect("array_map must resolve from the embedded stubs");
    assert!(
        !fi.template_params.is_empty(),
        "array_map must keep its @template stub patch when the \
         constant stub that defines it was parsed first"
    );
}

#[test]
fn constant_lookup_after_function_lookup_keeps_stub_patches() {
    let backend = Backend::new_test_with_full_stubs();

    assert!(
        backend
            .find_or_load_function(&["array_map"])
            .is_some_and(|fi| !fi.template_params.is_empty()),
        "array_map must resolve with its @template stub patch"
    );

    assert!(
        backend
            .lookup_global_constant("ARRAY_FILTER_USE_BOTH")
            .is_some(),
        "ARRAY_FILTER_USE_BOTH must resolve from the embedded stubs"
    );

    let fi = backend
        .find_or_load_function(&["array_map"])
        .expect("array_map must still resolve");
    assert!(
        !fi.template_params.is_empty(),
        "array_map must keep its @template stub patch after a \
         constant lookup re-registered the same stub file's functions"
    );
}

#[test]
fn constant_lookup_leaves_the_stub_files_classes_and_functions_alone() {
    let backend = Backend::new_test_with_full_stubs();

    let class = backend
        .load_stub_class("JsonSerializable")
        .expect("JsonSerializable must resolve from the embedded stubs");
    backend
        .find_or_load_function(&["json_encode"])
        .expect("json_encode must resolve from the embedded stubs");
    let function_uri = |backend: &Backend| {
        backend
            .symbols
            .global_functions
            .read()
            .get("json_encode")
            .map(|(uri, _)| uri.clone())
    };
    let class_uri = backend
        .symbols
        .fqn_uri_index
        .read()
        .get("JsonSerializable")
        .cloned();
    let json_encode_uri = function_uri(&backend);
    let key = (crate::atom::Atom::from("JsonSerializable"), Vec::new());
    backend
        .resolved_class_cache
        .write()
        .insert(key.clone(), std::sync::Arc::clone(&class));

    assert!(
        backend
            .lookup_global_constant("JSON_THROW_ON_ERROR")
            .is_some_and(|value| value.is_some()),
        "JSON_THROW_ON_ERROR must resolve with its value"
    );

    // Publishing the class again evicts its resolution and resolves it
    // anew on the spot, so a survivor is told apart by identity.
    assert!(
        backend
            .resolved_class_cache
            .read()
            .get(&key)
            .is_some_and(|cached| std::sync::Arc::ptr_eq(cached, &class)),
        "loading the constant must not evict a class its stub file declares"
    );
    assert_eq!(
        backend
            .symbols
            .fqn_uri_index
            .read()
            .get("JsonSerializable")
            .cloned(),
        class_uri,
        "the class stays declared where its own lookup loaded it"
    );
    assert_eq!(
        function_uri(&backend),
        json_encode_uri,
        "the function stays declared where its own lookup loaded it"
    );
}

#[test]
fn constant_lookup_does_not_declare_the_stub_files_classes() {
    let backend = Backend::new_test_with_full_stubs();

    assert!(
        backend
            .lookup_global_constant("JSON_THROW_ON_ERROR")
            .is_some_and(|value| value.is_some()),
        "JSON_THROW_ON_ERROR must resolve with its value"
    );
    assert!(
        backend
            .shared_classes_for_uri("phpantom-stub://const/JSON_THROW_ON_ERROR")
            .is_none(),
        "a constant lookup publishes only the constants"
    );
    assert!(
        backend.load_stub_class("JsonSerializable").is_some(),
        "the class still loads through its own lookup"
    );
    assert!(
        backend
            .lookup_global_constant("JSON_PRETTY_PRINT")
            .is_some_and(|value| value.is_some()),
        "the rest of the file's constants were published with the first"
    );
}
