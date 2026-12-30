use super::*;
use crate::atom::atom;
use crate::php_type::PhpType;
use crate::types::{ClassInfo, FunctionInfo};

fn empty_class(name: &str) -> ClassInfo {
    ClassInfo {
        name: atom(name),
        ..ClassInfo::default()
    }
}

fn empty_function(name: &str) -> FunctionInfo {
    FunctionInfo {
        name: atom(name),
        ..Default::default()
    }
}

#[test]
fn unrelated_class_not_patched() {
    let mut class = empty_class("MyApp\\Foo");
    let original_params = class.template_params.clone();

    apply_class_stub_patches(&mut class);

    assert_eq!(class.template_params, original_params);
    assert!(class.implements_generics.is_empty());
}

#[test]
fn iterator_iterator_gets_templates_and_mixin() {
    let mut class = empty_class("IteratorIterator");
    apply_class_stub_patches(&mut class);

    assert_eq!(
        class.template_params,
        vec![atom("TKey"), atom("TValue"), atom("TIterator")]
    );
    assert!(
        class
            .implements_generics
            .iter()
            .any(|(n, args)| n.as_str() == "OuterIterator" && args.len() == 2),
        "Should have @implements OuterIterator<TKey, TValue>"
    );
    assert_eq!(class.mixins, vec![atom("TIterator")]);
    assert!(
        class.template_param_bounds.contains_key(&atom("TIterator")),
        "TIterator should have a bound"
    );
}

fn param(name: &str, type_hint: &str) -> crate::types::ParameterInfo {
    crate::types::ParameterInfo {
        name: atom(name),
        is_required: true,
        type_hint: Some(PhpType::parse(type_hint)),
        native_type_hint: Some(PhpType::parse(type_hint)),
        description: None,
        default_value: None,
        is_variadic: false,
        is_reference: false,
        closure_this_type: None,
        param_out_type: None,
        callable_invocation: None,
        expected_values: None,
        is_docblock_only: false,
    }
}

#[test]
fn array_map_links_callback_to_array_element() {
    let mut func = empty_function("array_map");
    func.parameters = vec![param("$callback", "callable"), param("$array", "array")].into();
    func.return_type = Some(PhpType::parse("array"));

    apply_function_stub_patches(&mut func);

    assert_eq!(func.template_params, vec![atom("TValue")]);
    assert_eq!(
        func.template_bindings,
        vec![(atom("TValue"), atom("$array"))]
    );
    // The callback's first parameter is now `TValue`.
    let callback = &func.parameters[0];
    assert_eq!(
        callback.type_hint,
        Some(PhpType::parse("callable(TValue): mixed"))
    );
    // The array is `array<TValue>`.
    assert_eq!(
        func.parameters[1].type_hint,
        Some(PhpType::parse("array<TValue>"))
    );
    // The return type is left bare so the value-inspecting element
    // logic in raw_type_inference.rs stays authoritative.
    assert_eq!(func.return_type, Some(PhpType::parse("array")));
}

#[test]
fn array_filter_links_callback_to_array_element() {
    let mut func = empty_function("array_filter");
    func.parameters = vec![param("$array", "array"), param("$callback", "callable")].into();

    apply_function_stub_patches(&mut func);

    assert_eq!(func.template_params, vec![atom("TKey"), atom("TValue")]);
    assert_eq!(
        func.template_bindings,
        vec![
            (atom("TKey"), atom("$array")),
            (atom("TValue"), atom("$array"))
        ]
    );
    assert_eq!(
        func.parameters[0].type_hint,
        Some(PhpType::parse("array<TKey, TValue>"))
    );
    assert_eq!(
        func.parameters[1].type_hint,
        Some(PhpType::parse(
            "(callable(TValue): mixed)|(callable(TKey): mixed)|(callable(TValue, TKey): mixed)"
        ))
    );
}

#[test]
fn array_map_unexpected_shape_not_patched() {
    // A hand-written `@method array_map(...)` or a differently-shaped
    // stub must not be rewritten.
    let mut func = empty_function("array_map");
    func.parameters = vec![param("$other", "array")].into();

    apply_function_stub_patches(&mut func);

    assert!(func.template_params.is_empty());
    assert!(func.template_bindings.is_empty());
}

#[test]
fn range_gets_conditional_return() {
    let mut func = empty_function("range");
    apply_function_stub_patches(&mut func);
    assert!(
        func.conditional_return.is_some(),
        "range() should have a conditional return type after patching"
    );
}

#[test]
fn count_chars_gets_conditional_return() {
    let mut func = empty_function("count_chars");
    apply_function_stub_patches(&mut func);
    let cond = func
        .conditional_return
        .expect("count_chars() should have a conditional return type after patching");
    assert_eq!(
        cond.to_string(),
        "$mode is 0|1|2 ? array<int, int> : $mode is 3|4 ? string : array<int, int>|string"
    );
}

#[test]
fn str_word_count_gets_conditional_return() {
    let mut func = empty_function("str_word_count");
    apply_function_stub_patches(&mut func);
    let cond = func
        .conditional_return
        .expect("str_word_count() should have a conditional return type after patching");
    assert_eq!(
        cond.to_string(),
        "$format is 0 ? int : $format is 1 ? list<string> : \
         $format is 2 ? array<int, string> : list<string>|int"
    );
}

#[test]
fn stream_bucket_make_writeable_pre_84_becomes_stdclass() {
    let mut func = empty_function("stream_bucket_make_writeable");
    func.return_type = Some(PhpType::parse("object|null"));
    func.native_return_type = Some(PhpType::parse("object|null"));

    apply_function_stub_patches(&mut func);

    assert_eq!(func.return_type, Some(PhpType::parse("stdClass|null")));
    assert_eq!(
        func.native_return_type,
        Some(PhpType::parse("stdClass|null"))
    );
}

#[test]
fn stream_bucket_make_writeable_84_plus_unchanged() {
    let mut func = empty_function("stream_bucket_make_writeable");
    func.return_type = Some(PhpType::parse("StreamBucket|null"));
    func.native_return_type = Some(PhpType::parse("StreamBucket|null"));

    apply_function_stub_patches(&mut func);

    assert_eq!(func.return_type, Some(PhpType::parse("StreamBucket|null")));
    assert_eq!(
        func.native_return_type,
        Some(PhpType::parse("StreamBucket|null"))
    );
}

#[test]
fn ctype_family_and_define_accept_mixed() {
    for name in ["ctype_digit", "ctype_alpha", "ctype_xdigit"] {
        let mut func = empty_function(name);
        func.parameters = vec![param("$text", "string")].into();

        apply_function_stub_patches(&mut func);

        assert_eq!(
            func.parameters[0].type_hint,
            Some(PhpType::mixed()),
            "{name} should accept mixed"
        );
        assert_eq!(func.parameters[0].native_type_hint, Some(PhpType::mixed()));
    }

    let mut define = empty_function("define");
    define.parameters = vec![
        param("$constant_name", "string"),
        param("$value", "null|array|bool|int|float|string"),
    ]
    .into();

    apply_function_stub_patches(&mut define);

    assert_eq!(
        define.parameters[0].type_hint,
        Some(PhpType::string()),
        "the constant name is still a string"
    );
    assert_eq!(define.parameters[1].type_hint, Some(PhpType::mixed()));
}

/// Each conditional is keyed on the parameter that really decides the
/// return type, so a call that omits the argument is answered by that
/// parameter's declared default rather than by argument position.
#[test]
fn argument_dependent_builtins_get_conditional_returns() {
    /// A stub's name, its `(parameter, type)` list, and the conditional
    /// return type the patch is expected to give it.
    type PatchCase = (
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static str,
    );

    let cases: &[PatchCase] = &[
        (
            "pathinfo",
            &[("$path", "string"), ("$flags", "int")],
            "$flags is 15 ? $path is non-empty-string ? array{dirname: string, \
             basename: string, extension?: string, filename: string} : \
             array{dirname?: string, basename: string, extension?: string, \
             filename: string} : string",
        ),
        (
            "print_r",
            &[("$value", "mixed"), ("$return", "bool")],
            "$return is true ? string : true",
        ),
        (
            "base64_decode",
            &[("$string", "string"), ("$strict", "bool")],
            "$strict is true ? string|false : string",
        ),
        (
            "hrtime",
            &[("$as_number", "bool")],
            "$as_number is true ? int<1, max>|float : array{int<1, max>, int<0, 999999999>}",
        ),
        (
            "microtime",
            &[("$as_float", "bool")],
            "$as_float is true ? float : non-falsy-string",
        ),
        (
            "getenv",
            &[("$name", "string"), ("$local_only", "bool")],
            "$name is null ? array<string, string> : string|false",
        ),
        (
            "mb_convert_encoding",
            &[("$string", "array|string"), ("$to_encoding", "string")],
            "$string is array ? array<array-key, string> : string|false",
        ),
        (
            "abs",
            &[("$num", "int|float")],
            "$num is int ? int<0, max> : float",
        ),
    ];

    for (name, params, expected) in cases {
        let mut func = empty_function(name);
        func.parameters = params
            .iter()
            .map(|(n, t)| param(n, t))
            .collect::<Vec<_>>()
            .into();

        apply_function_stub_patches(&mut func);

        let cond = func
            .conditional_return
            .unwrap_or_else(|| panic!("{name} should have a conditional return type"));
        assert_eq!(cond.to_string(), *expected, "{name}");
    }
}

/// The pre-7.1 `$varname` spelling is what a call binds to on an older
/// configured PHP version, so the conditional follows the first parameter
/// rather than a hard-coded name.
#[test]
fn getenv_keys_on_whichever_name_parameter_the_stub_declares() {
    let mut func = empty_function("getenv");
    func.parameters = vec![param("$varname", "string"), param("$local_only", "bool")].into();

    apply_function_stub_patches(&mut func);

    assert_eq!(
        func.conditional_return.map(|c| c.to_string()).as_deref(),
        Some("$varname is null ? array<string, string> : string|false")
    );
}

/// A stub that does not declare the parameter the conditional keys on is
/// left alone: deciding the branch against whichever argument landed in
/// slot 0 is worse than the declared union.
#[test]
fn a_differently_shaped_stub_keeps_its_declared_return() {
    let mut func = empty_function("pathinfo");
    func.parameters = vec![param("$path", "string")].into();

    apply_function_stub_patches(&mut func);

    assert!(func.conditional_return.is_none());
}

#[test]
fn simple_xml_serialisers_get_conditional_returns() {
    let mut class = empty_class("SimpleXMLElement");
    for name in ["asXML", "saveXML"] {
        let mut method = crate::types::MethodInfo::virtual_method(name, Some("string|bool"));
        method.parameters = vec![param("$filename", "string|null")].into();
        class.methods.make_mut().push(std::sync::Arc::new(method));
    }

    apply_class_stub_patches(&mut class);

    for method in class.methods.iter() {
        assert_eq!(
            method.conditional_return().map(|c| c.to_string()),
            Some("$filename is null ? string|false : bool".to_string()),
            "{}",
            method.name
        );
    }
}

#[test]
fn simple_xml_magic_reads_are_nullable_and_inherited() {
    let mut class = empty_class("SimpleXMLElement");
    let mut get = crate::types::MethodInfo::virtual_method("__get", Some("static"));
    get.visibility = crate::types::Visibility::Private;
    let offset_get = crate::types::MethodInfo::virtual_method("offsetGet", Some("static"));
    class.methods.make_mut().push(std::sync::Arc::new(get));
    class
        .methods
        .make_mut()
        .push(std::sync::Arc::new(offset_get));

    apply_class_stub_patches(&mut class);

    let get = &class.methods[0];
    assert_eq!(get.visibility, crate::types::Visibility::Public);
    let get_return = get.return_type.as_ref().unwrap();
    assert!(get_return.is_benevolent());
    assert_eq!(
        get_return.strip_benevolence(),
        PhpType::parse("static|null")
    );
    assert_eq!(
        class.methods[1].return_type,
        Some(PhpType::parse("static|null"))
    );
}

#[test]
fn reflection_class_new_instance_args_loses_its_null_branch() {
    let mut class = empty_class("ReflectionClass");
    let mut method = crate::types::MethodInfo::virtual_method("newInstanceArgs", Some("T|null"));
    method.native_return_type = Some(PhpType::parse("?object"));
    class.methods.make_mut().push(std::sync::Arc::new(method));

    apply_class_stub_patches(&mut class);

    assert_eq!(class.methods[0].return_type, Some(PhpType::parse("T")));
    assert_eq!(
        class.methods[0].native_return_type,
        Some(PhpType::parse("object"))
    );
}

#[test]
fn reflection_class_leaves_an_already_non_null_return_alone() {
    let mut class = empty_class("ReflectionClass");
    let method = crate::types::MethodInfo::virtual_method("newInstanceArgs", Some("T"));
    class.methods.make_mut().push(std::sync::Arc::new(method));

    apply_class_stub_patches(&mut class);

    assert_eq!(class.methods[0].return_type, Some(PhpType::parse("T")));
}

#[test]
fn reflection_static_property_value_default_is_optional() {
    let mut class = empty_class("ReflectionClass");
    let mut method =
        crate::types::MethodInfo::virtual_method("getStaticPropertyValue", Some("mixed"));
    method.parameters = vec![param("$name", "string"), param("$default", "mixed")].into();
    class.methods.make_mut().push(std::sync::Arc::new(method));

    apply_class_stub_patches(&mut class);

    let params = &class.methods[0].parameters;
    assert!(params[0].is_required);
    assert!(!params[1].is_required);
}

#[test]
fn phar_set_stub_length_is_optional() {
    for name in ["Phar", "PharData"] {
        let mut class = empty_class(name);
        let mut method = crate::types::MethodInfo::virtual_method("setStub", Some("bool"));
        method.parameters = vec![param("$stub", "mixed"), param("$length", "int")].into();
        class.methods.make_mut().push(std::sync::Arc::new(method));

        apply_class_stub_patches(&mut class);

        let params = &class.methods[0].parameters;
        assert!(params[0].is_required, "{name}");
        assert!(!params[1].is_required, "{name}");
        assert_eq!(params[1].default_value.as_deref(), Some("-1"), "{name}");
    }
}

#[test]
fn spl_autoload_register_types_its_callback_parameter() {
    let mut func = empty_function("spl_autoload_register");
    func.parameters = vec![param("$callback", "?callable"), param("$throw", "bool")].into();

    apply_function_stub_patches(&mut func);

    assert_eq!(
        func.parameters[0].type_hint,
        Some(PhpType::parse("?callable(string): void"))
    );
    assert_eq!(func.parameters[1].type_hint, Some(PhpType::parse("bool")));
}

#[test]
fn builtins_that_keep_their_callback_mark_it_later_invoked() {
    use crate::types::CallableInvocation;

    for (name, callback) in [
        ("set_error_handler", "$callback"),
        ("set_exception_handler", "$callback"),
        ("spl_autoload_register", "$callback"),
        ("register_shutdown_function", "$callback"),
        ("register_tick_function", "$callback"),
        ("header_register_callback", "$callback"),
        ("pcntl_signal", "$handler"),
    ] {
        let mut func = empty_function(name);
        func.parameters = vec![param("$signal", "int"), param(callback, "callable")].into();

        apply_function_stub_patches(&mut func);

        assert_eq!(func.parameters[0].callable_invocation, None, "{name}");
        assert_eq!(
            func.parameters[1].callable_invocation,
            Some(CallableInvocation::Later),
            "{name}"
        );
    }

    let mut func = empty_function("call_user_func");
    func.parameters = vec![param("$callback", "callable")].into();
    apply_function_stub_patches(&mut func);
    assert_eq!(func.parameters[0].callable_invocation, None);
}

#[test]
fn spl_autoload_register_unexpected_shape_not_patched() {
    let mut func = empty_function("spl_autoload_register");
    func.parameters = vec![param("$other", "?callable")].into();

    apply_function_stub_patches(&mut func);

    assert_eq!(
        func.parameters[0].type_hint,
        Some(PhpType::parse("?callable"))
    );
}

#[test]
fn the_user_sort_family_types_its_comparison_callback() {
    for (name, compared) in [
        ("usort", "TValue"),
        ("uasort", "TValue"),
        ("uksort", "TKey"),
    ] {
        let mut func = empty_function(name);
        func.parameters = vec![param("$array", "array"), param("$callback", "callable")].into();

        apply_function_stub_patches(&mut func);

        assert_eq!(
            func.parameters[0].type_hint,
            Some(PhpType::parse("array<TKey, TValue>")),
            "{name} array parameter"
        );
        assert_eq!(
            func.parameters[1].type_hint,
            Some(PhpType::parse(&format!(
                "callable({compared}, {compared}): int"
            ))),
            "{name} callback parameter"
        );
        assert_eq!(
            func.template_bindings,
            vec![
                (atom("TKey"), atom("$array")),
                (atom("TValue"), atom("$array")),
            ],
            "{name} bindings"
        );
    }
}

#[test]
fn a_differently_shaped_sort_stub_is_not_patched() {
    let mut func = empty_function("usort");
    func.parameters = vec![param("$callback", "callable"), param("$array", "array")].into();

    apply_function_stub_patches(&mut func);

    assert!(func.template_params.is_empty());
    assert_eq!(
        func.parameters[0].type_hint,
        Some(PhpType::parse("callable"))
    );
}

#[test]
fn an_unrelated_function_keeps_its_parameter_types() {
    let mut func = empty_function("str_pad");
    func.parameters = vec![param("$string", "string")].into();

    apply_function_stub_patches(&mut func);

    assert_eq!(func.parameters[0].type_hint, Some(PhpType::string()));
}

#[test]
fn tempest_query_accepts_model_class_names_without_changing_native_types() {
    let mut function = empty_function("query");
    function.namespace = Some("Tempest\\Database".into());
    function.template_params = vec![atom("TModel")];
    let mut model = param("$model", "TModel");
    model.native_type_hint = Some(PhpType::parse("string|object"));
    function.parameters = vec![model].into();

    apply_third_party_function_patches(&mut function);

    assert_eq!(
        function.parameters[0].type_hint,
        Some(PhpType::parse("class-string<TModel>|TModel|string"))
    );
    assert_eq!(
        function.parameters[0].native_type_hint,
        Some(PhpType::parse("string|object"))
    );
}

#[test]
fn tempest_query_patch_leaves_namesakes_and_corrected_annotations_unchanged() {
    for (namespace, name, template, parameter, hint) in [
        (None, "query", "TModel", "$model", "TModel"),
        (Some("App"), "query", "TModel", "$model", "TModel"),
        (
            Some("Tempest\\Database"),
            "inspect",
            "TModel",
            "$model",
            "TModel",
        ),
        (
            Some("Tempest\\Database"),
            "query",
            "TOther",
            "$model",
            "TModel",
        ),
        (
            Some("Tempest\\Database"),
            "query",
            "TModel",
            "$other",
            "TModel",
        ),
        (
            Some("Tempest\\Database"),
            "query",
            "TModel",
            "$model",
            "class-string<TModel>|TModel|string",
        ),
    ] {
        let mut function = empty_function(name);
        function.namespace = namespace.map(str::to_string);
        function.template_params = vec![atom(template)];
        function.parameters = vec![param(parameter, hint)].into();
        apply_third_party_function_patches(&mut function);
        assert_eq!(function.parameters[0].type_hint, Some(PhpType::parse(hint)));
    }
    let mut function = empty_function("query");
    function.namespace = Some("Tempest\\Database".into());
    apply_third_party_function_patches(&mut function);
    assert!(function.parameters.is_empty());
    function.template_params = vec![atom("TModel")];
    apply_third_party_function_patches(&mut function);
    assert!(function.parameters.is_empty());
}

#[cfg(feature = "laravel")]
#[test]
fn blade_component_wrapper_keeps_an_upstream_generic_signature() {
    let mut class = empty_class(crate::blade::backing_class::INVOKABLE_VARIABLE);
    class.template_params.push(atom("TValue"));
    let invoke = crate::types::MethodInfo::virtual_method("__invoke", Some("TValue"));
    class.methods.make_mut().push(std::sync::Arc::new(invoke));

    apply_third_party_class_patches(&mut class);

    assert_eq!(class.template_params, [atom("TValue")]);
    assert_eq!(
        class.methods[0].return_type,
        Some(PhpType::named(atom("TValue")))
    );
}

/// Drupal's `ExtendableInterface` with an `extend()` method shaped by
/// `param_name` and `return_type`.
fn extendable_interface(param_name: &str, return_type: &str) -> ClassInfo {
    let mut class = empty_class("Drupal\\Core\\Database\\Query\\ExtendableInterface");
    let mut method = crate::types::MethodInfo::virtual_method("extend", Some(return_type));
    method.parameters = vec![param(param_name, "class-string")].into();
    class.methods.make_mut().push(std::sync::Arc::new(method));
    class
}

#[test]
fn drupal_extend_returns_the_extender_class_it_is_given() {
    let mut class = extendable_interface(
        "$extender_name",
        "Drupal\\Core\\Database\\Query\\ExtendableInterface",
    );

    apply_third_party_class_patches(&mut class);

    let method = &class.methods[0];
    assert_eq!(method.return_type, Some(PhpType::parse("TExtender")));
    assert_eq!(
        method.parameters[0].type_hint,
        Some(PhpType::parse("class-string<TExtender>"))
    );
    assert_eq!(method.template_params(), &[atom("TExtender")]);
}

#[test]
fn drupal_extend_keeps_a_declaration_core_has_changed() {
    for (param_name, return_type) in [
        (
            "$extender_name",
            "Drupal\\Core\\Database\\Query\\SelectInterface",
        ),
        (
            "$class",
            "Drupal\\Core\\Database\\Query\\ExtendableInterface",
        ),
    ] {
        let mut class = extendable_interface(param_name, return_type);

        apply_third_party_class_patches(&mut class);

        let method = &class.methods[0];
        assert_eq!(method.return_type, Some(PhpType::parse(return_type)));
        assert_eq!(
            method.parameters[0].type_hint,
            Some(PhpType::parse("class-string"))
        );
        assert!(method.template_params().is_empty());
    }
}

#[test]
fn drupal_extend_keeps_a_parameter_core_no_longer_types_as_a_class_string() {
    let mut class = empty_class("Drupal\\Core\\Database\\Query\\ExtendableInterface");
    let mut method = crate::types::MethodInfo::virtual_method(
        "extend",
        Some("Drupal\\Core\\Database\\Query\\ExtendableInterface"),
    );
    method.parameters = vec![param("$extender_name", "string")].into();
    class.methods.make_mut().push(std::sync::Arc::new(method));

    apply_third_party_class_patches(&mut class);

    let method = &class.methods[0];
    assert_eq!(
        method.parameters[0].type_hint,
        Some(PhpType::parse("string"))
    );
    assert!(method.template_params().is_empty());
}

/// `Drupal\Core\Url` with a `toString()` returning `return_type` and taking
/// one parameter named `flag`.
fn drupal_url(return_type: Option<&str>, flag: &str) -> ClassInfo {
    let mut class = empty_class("Drupal\\Core\\Url");
    let mut method = crate::types::MethodInfo::virtual_method("toString", return_type);
    method.parameters = vec![param(flag, "bool")].into();
    class.methods.make_mut().push(std::sync::Arc::new(method));
    class
}

#[test]
fn drupal_url_methods_return_a_string_unless_asked_for_metadata() {
    for declared in [
        Some("string|Drupal\\Core\\GeneratedUrl"),
        Some("Drupal\\Core\\GeneratedUrl|string"),
        None,
    ] {
        let mut class = drupal_url(declared, "$collect_bubbleable_metadata");

        apply_third_party_class_patches(&mut class);

        assert_eq!(
            class.methods[0].conditional_return().map(|c| c.to_string()),
            Some(
                "$collect_bubbleable_metadata is true ? Drupal\\Core\\GeneratedUrl : string"
                    .to_string()
            ),
            "{declared:?}"
        );
    }
}

#[test]
fn drupal_url_methods_that_core_already_narrowed_are_left_alone() {
    for (declared, flag) in [
        (Some("string"), "$collect_bubbleable_metadata"),
        (
            Some("string|Drupal\\Core\\GeneratedUrl"),
            "$collect_metadata",
        ),
    ] {
        let mut class = drupal_url(declared, flag);

        apply_third_party_class_patches(&mut class);

        assert!(
            class.methods[0].conditional_return().is_none(),
            "{declared:?} {flag}"
        );
    }
}

/// Laravel's query builder with one method taking `params`, each a name
/// and its docblock type.
fn query_builder_method(name: &str, params: &[(&str, &str)]) -> ClassInfo {
    let mut class = empty_class("Illuminate\\Database\\Query\\Builder");
    let mut method = crate::types::MethodInfo::virtual_method(name, Some("static"));
    method.parameters = params
        .iter()
        .map(|(name, hint)| param(name, hint))
        .collect::<Vec<_>>()
        .into();
    class.methods.make_mut().push(std::sync::Arc::new(method));
    class
}

#[cfg(feature = "laravel")]
#[test]
fn query_builder_closures_get_the_query_they_are_called_with() {
    for (method, params, position, expected) in [
        (
            "where",
            &[("$column", "Closure|string|array"), ("$operator", "mixed")][..],
            0,
            "(Closure(static): mixed)|string|array",
        ),
        (
            "whereExists",
            &[("$callback", "Closure|Illuminate\\Database\\Query\\Builder")][..],
            0,
            "(Closure(static): mixed)|Illuminate\\Database\\Query\\Builder",
        ),
        (
            "leftJoin",
            &[("$table", "string"), ("$first", "Closure|string")][..],
            1,
            "(Closure(Illuminate\\Database\\Query\\JoinClause): mixed)|string",
        ),
    ] {
        let mut class = query_builder_method(method, params);

        apply_third_party_class_patches(&mut class);

        assert_eq!(
            class.methods[0].parameters[position].type_hint,
            Some(PhpType::parse(expected)),
            "{method}"
        );
    }
}

#[test]
fn query_builder_closures_that_get_no_query_are_left_alone() {
    for (method, params) in [
        (
            "paginate",
            &[("$perPage", "int|Closure"), ("$total", "Closure|int|null")][..],
        ),
        (
            "where",
            &[("$column", "(Closure(static): mixed)|string")][..],
        ),
        ("from", &[("$table", "string")][..]),
    ] {
        let mut class = query_builder_method(method, params);

        apply_third_party_class_patches(&mut class);

        for (i, (_, hint)) in params.iter().enumerate() {
            assert_eq!(
                class.methods[0].parameters[i].type_hint,
                Some(PhpType::parse(hint)),
                "{method}"
            );
        }
    }
}

/// A Magento class `fqn` declaring one method `name` with `params`, each a
/// name and the docblock type it is given, returning `return_type`.
fn magento_class(
    fqn: &str,
    name: &str,
    params: &[(&str, &str)],
    return_type: Option<&str>,
) -> ClassInfo {
    let mut class = empty_class(fqn);
    let mut method = crate::types::MethodInfo::virtual_method(name, return_type);
    method.is_virtual = false;
    method.parameters = params
        .iter()
        .map(|(name, ty)| crate::types::ParameterInfo {
            native_type_hint: None,
            ..param(name, ty)
        })
        .collect::<Vec<_>>()
        .into();
    class.methods.make_mut().push(std::sync::Arc::new(method));
    class
}

#[test]
fn magento_zend_db_select_fluent_methods_return_static() {
    let mut class = magento_class("Zend_Db_Select", "where", &[], Some("Zend_Db_Select"));
    let assemble = crate::types::MethodInfo::virtual_method("assemble", Some("string|null"));
    class.methods.make_mut().push(std::sync::Arc::new(assemble));

    apply_third_party_class_patches(&mut class);

    assert_eq!(class.methods[0].return_type, Some(PhpType::parse("static")));
    assert_eq!(
        class.methods[1].return_type,
        Some(PhpType::parse("string|null"))
    );
}

#[test]
fn magento_resolvers_are_handed_the_graphql_modules_context() {
    {
        let fqn = "Magento\\Framework\\GraphQl\\Query\\ResolverInterface";
        let mut class = magento_class(
            fqn,
            "resolve",
            &[
                (
                    "$field",
                    "Magento\\Framework\\GraphQl\\Config\\Element\\Field",
                ),
                (
                    "$context",
                    "Magento\\Framework\\GraphQl\\Query\\Resolver\\ContextInterface",
                ),
            ],
            None,
        );

        apply_third_party_class_patches(&mut class);

        let params = &class.methods[0].parameters;
        assert_eq!(
            params[1].type_hint,
            Some(PhpType::parse(
                "Magento\\GraphQl\\Model\\Query\\ContextInterface"
            )),
            "{fqn}"
        );
        assert_eq!(
            params[0].type_hint,
            Some(PhpType::parse(
                "Magento\\Framework\\GraphQl\\Config\\Element\\Field"
            )),
            "{fqn}"
        );
    }
}

#[test]
fn magento_messages_take_a_phrase() {
    let mut class = magento_class(
        "Magento\\Framework\\Message\\ManagerInterface",
        "addErrorMessage",
        &[("$message", "string"), ("$group", "string|null")],
        Some("Magento\\Framework\\Message\\ManagerInterface"),
    );
    let mut exception = magento_class(
        "Magento\\Framework\\Message\\ManagerInterface",
        "addExceptionMessage",
        &[
            ("$exception", "Exception"),
            ("$alternativeText", "string|null"),
        ],
        None,
    );
    class
        .methods
        .make_mut()
        .push(exception.methods.make_mut().remove(0));

    apply_third_party_class_patches(&mut class);

    let params = &class.methods[0].parameters;
    assert_eq!(
        params[0].type_hint,
        Some(PhpType::parse("string|Stringable"))
    );
    assert_eq!(params[1].type_hint, Some(PhpType::parse("string|null")));
    assert_eq!(
        class.methods[1].parameters[1].type_hint,
        Some(PhpType::parse("string|Stringable|null"))
    );
}

#[test]
fn magento_messages_declared_otherwise_are_left_alone() {
    for (declared, native) in [("string|\\Stringable", false), ("string", true)] {
        let mut class = magento_class(
            "Magento\\Framework\\Message\\MessageInterface",
            "setText",
            &[("$text", declared)],
            Some("$this"),
        );
        if native {
            class.methods.make_mut()[0] = std::sync::Arc::new({
                let mut method = (*class.methods[0]).clone();
                method.parameters.make_mut()[0].native_type_hint = Some(PhpType::parse("string"));
                method
            });
        }

        apply_third_party_class_patches(&mut class);

        assert_eq!(
            class.methods[0].parameters[0].type_hint,
            Some(PhpType::parse(declared)),
            "{declared} {native}"
        );
    }
}

#[test]
fn magento_escaper_returns_strings_for_an_array_and_a_string_otherwise() {
    let mut class = magento_class(
        "Magento\\Framework\\Escaper",
        "escapeHtml",
        &[("$data", "string|array"), ("$allowedTags", "array|null")],
        Some("string|array"),
    );

    apply_third_party_class_patches(&mut class);

    let method = &class.methods[0];
    assert_eq!(
        method.conditional_return().map(|c| c.to_string()),
        Some("$data is array ? array<string> : string".to_string())
    );
    assert_eq!(
        method.parameters[0].type_hint,
        Some(PhpType::parse(
            "string|int|float|Stringable|array<string|int|float|Stringable>"
        ))
    );
}

#[test]
fn magento_escaper_that_core_already_narrowed_is_left_alone() {
    let declared = "($data is array ? string[] : string)";
    let mut class = magento_class(
        "Magento\\Framework\\Escaper",
        "escapeHtml",
        &[("$data", "string|int|float|\\Stringable|array")],
        Some(declared),
    );

    apply_third_party_class_patches(&mut class);

    let method = &class.methods[0];
    assert!(method.conditional_return().is_none());
    assert_eq!(method.return_type, Some(PhpType::parse(declared)));
    assert_eq!(
        method.parameters[0].type_hint,
        Some(PhpType::parse("string|int|float|\\Stringable|array"))
    );
}

#[test]
fn magento_store_interface_gains_its_base_url() {
    let mut store = empty_class("Magento\\Store\\Api\\Data\\StoreInterface");
    apply_third_party_class_patches(&mut store);
    let added = store.get_method("getBaseUrl").expect("getBaseUrl added");
    assert!(added.is_virtual);
    assert_eq!(added.return_type, Some(PhpType::parse("string")));
    assert_eq!(added.parameters.len(), 2);
    assert!(added.parameters.iter().all(|p| !p.is_required));
}

#[test]
fn magento_layout_creates_the_block_it_is_named() {
    let mut class = magento_class(
        "Magento\\Framework\\View\\LayoutInterface",
        "addBlock",
        &[(
            "$block",
            "string|Magento\\Framework\\View\\Element\\AbstractBlock",
        )],
        Some("Magento\\Framework\\View\\Element\\BlockInterface"),
    );

    apply_third_party_class_patches(&mut class);

    let method = &class.methods[0];
    assert_eq!(method.return_type, Some(PhpType::parse("T")));
    assert_eq!(
        method.parameters[0].type_hint,
        Some(PhpType::parse("class-string<T>|string|T"))
    );
    assert_eq!(
        method.template_param_bounds().get(&atom("T")),
        Some(&PhpType::parse(
            "Magento\\Framework\\View\\Element\\BlockInterface"
        ))
    );
}

/// The stub declares a bare `array`, without the template its siblings have.
#[test]
fn reflection_constant_get_attributes_lists_the_requested_attribute() {
    let mut class = empty_class("ReflectionConstant");
    class
        .methods
        .push(std::sync::Arc::new(crate::types::MethodInfo {
            parameters: vec![param("$name", "?string"), param("$flags", "int")].into(),
            ..crate::types::MethodInfo::virtual_method("getAttributes", Some("array"))
        }));

    apply_class_stub_patches(&mut class);

    let method = &class.methods[0];
    assert_eq!(
        method.return_type,
        Some(PhpType::parse("list<ReflectionAttribute<T>>"))
    );
    assert_eq!(
        method.parameters[0].type_hint,
        Some(PhpType::parse("class-string<T>|null"))
    );
    assert_eq!(method.template_params(), [atom("T")]);
    assert_eq!(method.template_bindings(), [(atom("T"), atom("$name"))]);
}
