use super::text_args::class_const_condition_parts;
use super::*;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::types::ClassInfo;
use crate::types::ClassLikeKind;
use std::sync::Arc;

/// A single required parameter with the given name (including `$`).
fn param(name: &str) -> ParameterInfo {
    ParameterInfo {
        name: crate::atom::atom(name),
        is_required: true,
        type_hint: None,
        native_type_hint: None,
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

/// An optional parameter with the given declared default value.
fn param_with_default(name: &str, default: &str) -> ParameterInfo {
    ParameterInfo {
        is_required: false,
        default_value: Some(default.to_string()),
        ..param(name)
    }
}

/// Resolve a `str_word_count`-style conditional keyed on the value of a
/// `$format` parameter that defaults to `0`.
fn resolve_word_count(text_args: &str) -> Option<String> {
    let cond = PhpType::parse(
        "($format is 0 ? int : ($format is 1 ? list<string> : ($format is 2 ? array<int, string> : list<string>|int)))",
    );
    let params = [param("$string"), param_with_default("$format", "0")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let tpl = TemplateContext::with_params(&[]);
    resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        text_args,
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string())
}

/// An omitted argument takes the parameter's declared default, so the
/// condition on `$format` is decided by that `0` rather than left open.
#[test]
fn omitted_argument_is_decided_by_its_declared_default() {
    assert_eq!(resolve_word_count("$text").as_deref(), Some("int"));
}

/// A value condition compares literal values, so an explicit int argument
/// picks its own branch.
#[test]
fn int_literal_argument_matches_value_condition() {
    assert_eq!(
        resolve_word_count("$text, 1").as_deref(),
        Some("list<string>")
    );
    assert_eq!(
        resolve_word_count("$text, 2").as_deref(),
        Some("array<int, string>")
    );
    // Comparison is by value, not by spelling.
    assert_eq!(
        resolve_word_count("$text, 0x1").as_deref(),
        Some("list<string>")
    );
}

/// A named argument reaches the parameter it targets rather than the slot
/// it sits in.
#[test]
fn named_argument_matches_value_condition() {
    assert_eq!(
        resolve_word_count("$text, format: 1").as_deref(),
        Some("list<string>")
    );
}

/// An argument that is not a literal decides nothing, and with no resolver
/// to fall back on the conditional collapses to its final else branch —
/// every value the call could return.
#[test]
fn non_literal_argument_leaves_value_condition_undecided() {
    assert_eq!(
        resolve_word_count("$text, $format").as_deref(),
        Some("list<string>|int")
    );
}

/// A nested condition is judged against what the enclosing condition left
/// of the argument: `?int` reaches the inner `is int` only as `int`, so the
/// inner else branch is unreachable.
#[test]
fn nested_condition_sees_argument_narrowed_by_outer_condition() {
    let resolve = |conditional: &str| {
        let cond = PhpType::parse(conditional);
        let params = [param("$value")];
        let loader: &ResolvedClassLoader<'_> = &|_| None;
        let resolver = |_: &str| Some(PhpType::parse("?int"));
        let tpl = TemplateContext {
            defaults: None,
            params: &[],
            bindings: &[],
            arg_type_resolver: Some(&resolver),
            default_type_resolver: None,
            this_type: None,
            subs: None,
        };
        resolve_conditional_with_text_args_and_defaults(
            &cond,
            &params,
            "$value",
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };
    assert_eq!(
        resolve("($value is null ? Empty : ($value is int ? Number : Other))").as_deref(),
        Some("Empty|Number")
    );
    assert_eq!(
        resolve("($value is int ? Number : ($value is null ? Empty : Other))").as_deref(),
        Some("Number|Empty")
    );
}

/// Resolve a `pathinfo`-style value conditional with a resolver that
/// answers for named constants, returning the resolved type's display
/// string.
fn resolve_pathinfo(text_args: &str) -> Option<String> {
    let cond = PhpType::parse("($flags is 15 ? Shape : string)");
    let params = [param("$path"), param_with_default("$flags", "PATHINFO_ALL")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let resolver = |t: &str| match t.trim() {
        "PATHINFO_ALL" => Some(PhpType::literal_int("15")),
        "PATHINFO_FILENAME" => Some(PhpType::literal_int("8")),
        _ => None,
    };
    let default_resolver = |t: &str, _: Option<&str>| resolver(t);
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: Some(&default_resolver),
        this_type: None,
        subs: None,
    };
    resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        text_args,
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string())
}

/// A named constant is not a syntactic literal, but its resolved type is
/// one, so it settles a value condition both ways.
#[test]
fn value_condition_is_decided_by_a_resolved_literal() {
    assert_eq!(resolve_pathinfo("$path").as_deref(), Some("Shape"));
    assert_eq!(
        resolve_pathinfo("$path, PATHINFO_ALL").as_deref(),
        Some("Shape")
    );
    assert_eq!(
        resolve_pathinfo("$path, PATHINFO_FILENAME").as_deref(),
        Some("string")
    );
}

/// An argument whose value cannot be pinned down really may take either
/// branch, so both are returned rather than committing to the else.
#[test]
fn undecidable_value_condition_unions_branches() {
    assert_eq!(
        resolve_pathinfo("$path, $flags").as_deref(),
        Some("Shape|string")
    );
}

/// A parameter default written `self::SOME_CONST` (mirroring
/// `ContainerInterface::get()`'s `$invalidBehavior`) is written inside
/// the method that declares it, so its `self` must resolve against that
/// declaring class, not whichever unrelated class the call happens to
/// sit in — otherwise the constant is never found and the condition is
/// left undecided.
#[test]
fn omitted_default_self_const_resolves_against_declaring_class() {
    let cond = PhpType::parse("($mode is 1 ? Found : Found|null)");
    let params = [
        param("$id"),
        param_with_default("$mode", "self::EXCEPTION_ON_INVALID_REFERENCE"),
    ];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    // Fully qualified, so a call site inside a namespace does not read
    // the declaring class relative to its own.  The default is read where
    // the method declares it, so only that resolver knows the constant.
    let call_site_resolver = |_: &str| None;
    let default_resolver = |t: &str, _: Option<&str>| match t.trim() {
        "\\Vendor\\Di\\ContainerInterface::EXCEPTION_ON_INVALID_REFERENCE" => {
            Some(PhpType::literal_int("1"))
        }
        _ => None,
    };
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&call_site_resolver),
        default_type_resolver: Some(&default_resolver),
        this_type: None,
        subs: None,
    };
    // The call sits in an unrelated class; only the declaring class
    // resolves the default's `self` to the constant the resolver knows.
    let resolved = resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        "Service::class",
        None,
        ConditionalClassContext {
            calling: Some("App\\Controller"),
            declaring: Some("Vendor\\Di\\ContainerInterface"),
            written_class: None,
            namespace: None,
        },
        loader,
        &tpl,
    )
    .map(|t| t.to_string());
    assert_eq!(resolved.as_deref(), Some("Found"));
}

/// `is true` and `is false` name one boolean value each, so the two
/// literals pick different branches instead of both reading as `is bool`.
#[test]
fn boolean_literal_arguments_decide_is_true_conditions() {
    let params = [param("$value"), param_with_default("$flag", "false")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let tpl = TemplateContext::with_params(&[]);
    let resolve = |cond: &str, text_args: &str| {
        resolve_conditional_with_text_args_and_defaults(
            &PhpType::parse(cond),
            &params,
            text_args,
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };

    let is_true = "($flag is true ? Then : Else)";
    assert_eq!(resolve(is_true, "$value, true").as_deref(), Some("Then"));
    assert_eq!(resolve(is_true, "$value, false").as_deref(), Some("Else"));
    // The declared default answers for the omitted argument.
    assert_eq!(resolve(is_true, "$value").as_deref(), Some("Else"));

    let is_false = "($flag is false ? Then : Else)";
    assert_eq!(resolve(is_false, "$value, false").as_deref(), Some("Then"));
    assert_eq!(resolve(is_false, "$value, true").as_deref(), Some("Else"));

    // A plain `is bool` is satisfied by either literal.
    let is_bool = "($flag is bool ? Then : Else)";
    assert_eq!(resolve(is_bool, "$value, true").as_deref(), Some("Then"));
    assert_eq!(resolve(is_bool, "$value, false").as_deref(), Some("Then"));
}

/// `\true`, `\false` and `\null`, the way stub generators write defaults,
/// are the same values as the bare keywords.
#[test]
fn fully_qualified_keyword_defaults_decide_conditions() {
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let tpl = TemplateContext::with_params(&[]);
    let resolve = |cond: &str, default: &str, text_args: &str| {
        let params = [param("$value"), param_with_default("$flag", default)];
        resolve_conditional_with_text_args_and_defaults(
            &PhpType::parse(cond),
            &params,
            text_args,
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };

    let is_true = "($flag is true ? Then : Else)";
    assert_eq!(
        resolve(is_true, "\\true", "$value").as_deref(),
        Some("Then")
    );
    assert_eq!(
        resolve(is_true, "\\false", "$value").as_deref(),
        Some("Else")
    );
    assert_eq!(
        resolve(is_true, "\\TRUE", "$value").as_deref(),
        Some("Then")
    );
    assert_eq!(
        resolve(is_true, "true", "$value, \\false").as_deref(),
        Some("Else")
    );

    let is_null = "($flag is null ? Then : Else)";
    assert_eq!(
        resolve(is_null, "\\null", "$value").as_deref(),
        Some("Then")
    );
    assert_eq!(
        resolve(is_null, "\\false", "$value").as_deref(),
        Some("Else")
    );
}

/// A resolved `bool` cannot settle `is true`: the argument really may be
/// either value. A resolved `true`/`false` can.
#[test]
fn is_true_condition_needs_a_resolved_boolean_value() {
    let params = [param("$flag")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let resolve = |resolved: PhpType| {
        let resolver = |_: &str| Some(resolved.clone());
        let tpl = TemplateContext {
            defaults: None,
            params: &[],
            bindings: &[],
            arg_type_resolver: Some(&resolver),
            default_type_resolver: None,
            this_type: None,
            subs: None,
        };
        resolve_conditional_with_text_args_and_defaults(
            &PhpType::parse("($flag is true ? Then : Else)"),
            &params,
            "$flag",
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };

    assert_eq!(resolve(PhpType::parse("true")).as_deref(), Some("Then"));
    assert_eq!(resolve(PhpType::parse("false")).as_deref(), Some("Else"));
    assert_eq!(
        resolve(PhpType::bool()).as_deref(),
        Some("Then|Else"),
        "a plain bool leaves both branches open"
    );
}

/// With no arguments at all, the no-args path decides the condition from
/// the declared default the same way the text path does.
#[test]
fn no_args_path_is_decided_by_declared_default() {
    let cond = PhpType::parse("($format is 0 ? int : list<string>)");
    let params = [param_with_default("$format", "0")];
    assert_eq!(
        resolve_conditional_without_args(&cond, &params).map(|t| t.to_string()),
        Some("int".to_string())
    );

    // A non-null default no longer reads as null just because the
    // parameter is optional.
    let nullable = PhpType::parse("($format is null ? int : list<string>)");
    assert_eq!(
        resolve_conditional_without_args(&nullable, &params).map(|t| t.to_string()),
        Some("list<string>".to_string())
    );
}

/// Resolve a `PDOStatement::fetch`-style conditional keyed on the fetch
/// mode class constant, returning the resolved type's display string.
fn resolve_fetch(text_args: &str) -> Option<String> {
    // ($mode is PDO::FETCH_OBJ ? \stdClass|false
    //   : ($mode is PDO::FETCH_ASSOC ? array<string, mixed>|false : mixed))
    let cond = PhpType::parse(
        "($mode is PDO::FETCH_OBJ ? \\stdClass|false : ($mode is PDO::FETCH_ASSOC ? array<string, mixed>|false : mixed))",
    );
    let params = [param("$mode")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let tpl = TemplateContext::with_params(&[]);
    resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        text_args,
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string())
}

#[test]
fn class_const_condition_selects_matching_branch() {
    assert!(
        resolve_fetch("\\PDO::FETCH_OBJ")
            .unwrap()
            .contains("stdClass")
    );
    assert!(
        resolve_fetch("\\PDO::FETCH_ASSOC")
            .unwrap()
            .contains("array")
    );
}

#[test]
fn class_const_condition_ignores_leading_backslash() {
    // Argument without a leading backslash still matches the condition.
    assert!(
        resolve_fetch("PDO::FETCH_OBJ")
            .unwrap()
            .contains("stdClass")
    );
}

#[test]
fn class_const_condition_unlisted_mode_falls_through() {
    // A mode with no dedicated branch reaches the `mixed` else branch.
    // `mixed` is informative (a value of unknown type), so it flows
    // through rather than yielding no resolved type.
    assert_eq!(
        resolve_fetch("\\PDO::FETCH_COLUMN").as_deref(),
        Some("mixed")
    );
}

#[test]
fn class_const_condition_requires_matching_class() {
    // The same constant name on a different class must not match the
    // `PDO::FETCH_OBJ` branch — it falls through past every PDO branch to
    // the `mixed` else, which flows through as `mixed`.
    assert_eq!(resolve_fetch("Other::FETCH_OBJ").as_deref(), Some("mixed"));
    // A different class whose constant matches an inner branch also fails.
    assert_eq!(
        resolve_fetch("Other::FETCH_ASSOC").as_deref(),
        Some("mixed")
    );
}

#[test]
fn class_const_condition_parts_rejects_non_constants() {
    assert!(class_const_condition_parts(&PhpType::named(atom("string"))).is_none());
    assert!(class_const_condition_parts(&PhpType::raw("Foo::*")).is_none());
    assert!(class_const_condition_parts(&PhpType::raw("Foo::class")).is_none());
    assert_eq!(
        class_const_condition_parts(&PhpType::raw("PDO::FETCH_OBJ")),
        Some(("PDO", "FETCH_OBJ"))
    );
}

/// A `$x is (array|string)` condition with a string-literal argument
/// takes the then-branch, mirroring Laravel's `keyBy`/`groupBy` key type.
#[test]
fn union_scalar_condition_with_string_literal_takes_then() {
    let cond = PhpType::parse("($key is (array|string) ? array-key : ObjectKey)");
    let params = [param("$key")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let tpl = TemplateContext::with_params(&[]);
    let resolved = resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        "'field'",
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string());
    assert_eq!(resolved.as_deref(), Some("array-key"));
}

/// An `is string` condition whose argument is a non-literal expression
/// (a method-call chain) is decided from the argument's resolved type
/// via the resolver, taking the then-branch when it is a string.
#[test]
fn is_string_condition_uses_resolved_arg_type() {
    let cond = PhpType::parse("($subject is string ? string : list<string>)");
    let params = [param("$subject")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let resolver = |t: &str| {
        if t == "$obj->toHtml()" {
            Some(PhpType::named(atom("string")))
        } else {
            None
        }
    };
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    let resolved = resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        "$obj->toHtml()",
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string());
    assert_eq!(resolved.as_deref(), Some("string"));
}

#[test]
fn scalar_conditions_classify_resolved_int_and_float_literals() {
    let params = [param("$value")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;

    for (condition_type, literal, expected) in [
        ("int", PhpType::literal_int("1"), "IntBranch"),
        ("float", PhpType::literal_float("1.5"), "FloatBranch"),
    ] {
        let cond = PhpType::parse(&format!(
            "($value is {condition_type} ? {expected} : ElseBranch)"
        ));
        let resolver = |_: &str| Some(literal.clone());
        let tpl = TemplateContext {
            defaults: None,
            params: &[],
            bindings: &[],
            arg_type_resolver: Some(&resolver),
            default_type_resolver: None,
            this_type: None,
            subs: None,
        };
        let resolved = resolve_conditional_with_text_args_and_defaults(
            &cond,
            &params,
            "$value",
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        );
        assert_eq!(
            resolved.as_ref().map(ToString::to_string).as_deref(),
            Some(expected)
        );
    }
}

/// When the argument's type cannot be resolved (e.g. a magic property
/// chain that resolves to `mixed`) an `is string` condition is genuinely
/// undecidable, so the result is the union of both branches rather than a
/// commitment to the else branch.
#[test]
fn undecidable_is_string_condition_unions_branches() {
    let cond = PhpType::parse("($subject is string ? string : list<string>)");
    let params = [param("$subject")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    // Resolver that cannot resolve the argument (returns None).
    let resolver = |_: &str| None;
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    let resolved = resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        "$obj->magic->toHtml()",
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string());
    assert_eq!(resolved.as_deref(), Some("string|list<string>"));
}

/// An argument whose resolved type is mutually exclusive with the
/// condition (a closure against `array|string`) takes the else branch,
/// not the union — this keeps `Collection::groupBy(fn …)` resolving to
/// its non-array key type.
#[test]
fn closure_arg_refutes_array_or_string_condition() {
    let cond = PhpType::parse("($groupBy is (array|string) ? array-key : Value)");
    let params = [param("$groupBy")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let resolver = |_: &str| Some(PhpType::named(atom("Closure")));
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    let resolved = resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        "fn($x) => $x->value",
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string());
    assert_eq!(resolved.as_deref(), Some("Value"));
}

/// Without a resolver an unclassifiable `is string` argument falls
/// through to the else branch (unchanged conservative default).
#[test]
fn is_string_condition_without_resolver_falls_to_else() {
    let cond = PhpType::parse("($subject is string ? string : list<string>)");
    let params = [param("$subject")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let tpl = TemplateContext::with_params(&[]);
    let resolved = resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        "$obj->toHtml()",
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string());
    assert_eq!(resolved.as_deref(), Some("list<string>"));
}

/// A conditional nested inside a generic wrapper is collapsed against
/// the call arguments rather than surviving raw.
#[test]
fn nested_conditional_in_generic_is_evaluated() {
    let ty = PhpType::parse("Collection<($key is (array|string) ? array-key : ObjectKey), Value>");
    assert!(ty.contains_conditional());
    let params = [param("$key")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let tpl = TemplateContext::with_params(&[]);
    let evaluated = evaluate_nested_conditionals_text(
        &ty,
        &params,
        "'field'",
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    );
    assert!(!evaluated.contains_conditional());
    assert_eq!(evaluated.to_string(), "Collection<array-key, Value>");
}

/// A multi-level conditional whose branches are resolved via a template
/// default (as in Laravel's `groupBy`) collapses fully — the template
/// default resolver returns a branch that is itself a conditional, and
/// the evaluator must keep collapsing rather than leaving a raw residue.
#[test]
fn nested_template_default_conditional_collapses_fully() {
    // static<($g is array|string ? array-key
    //   : (T is \UnitEnum ? array-key : (T is \Stringable ? string : T))), V>
    let ty = PhpType::parse(
        "Collection<($g is (array|string) ? array-key : (T is \\UnitEnum ? array-key : (T is \\Stringable ? string : T))), V>",
    );
    let params = [param("$g")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    // The closure return type binds T to a nullable string key. As in the
    // real call path, template substitution runs before the evaluator, so
    // every `T` in a branch position is already concrete; only the `T is
    // …` condition subjects (carried in the conditional's `param` field)
    // remain and are evaluated via the template defaults.
    let mut defaults = HashMap::new();
    defaults.insert(
        "T".to_string(),
        PhpType::union(vec![
            PhpType::named(atom("string")),
            PhpType::named(atom("null")),
        ]),
    );
    let ty = ty.substitute(&defaults);
    assert!(ty.contains_conditional());
    let resolver = |_: &str| Some(PhpType::named(atom("Closure")));
    let tpl = TemplateContext {
        defaults: Some(&defaults),
        params: &[crate::atom::atom("T")],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    let evaluated = evaluate_nested_conditionals_text(
        &ty,
        &params,
        "fn($x) => $x->value",
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    );
    assert!(
        !evaluated.contains_conditional(),
        "residual conditional left in {evaluated}"
    );
    assert_eq!(evaluated.to_string(), "Collection<string|null, V>");
}

/// A loader answering for an Eloquent-shaped hierarchy: `Collection`
/// implements `Arrayable`, `Order` extends `Model`, and nothing else
/// relates to anything.
fn eloquent_loader(name: Fqn<'_>) -> Option<Arc<ClassInfo>> {
    let name = name.as_str();
    let class = |name: &str, parent: Option<&str>, interfaces: &[&str], kind| ClassInfo {
        name: atom(name),
        parent_class: parent.map(atom),
        interfaces: interfaces.iter().map(|i| atom(i)).collect(),
        kind,
        ..ClassInfo::default()
    };
    let info = match name.trim_start_matches('\\') {
        "Collection" => class("Collection", None, &["Arrayable"], ClassLikeKind::Class),
        "Arrayable" => class("Arrayable", None, &[], ClassLikeKind::Interface),
        "Model" => class("Model", None, &[], ClassLikeKind::Class),
        "Order" => class("Order", Some("Model"), &[], ClassLikeKind::Class),
        _ => return None,
    };
    Some(Arc::new(info))
}

/// Resolve an Eloquent `find`-shaped conditional against an argument of
/// the given resolved type.
fn resolve_find(arg_type: Option<PhpType>) -> Option<String> {
    let cond = PhpType::parse("($id is array<mixed>|Arrayable ? Collection : Order|null)");
    let params = [param("$id")];
    let loader: &ResolvedClassLoader<'_> = &eloquent_loader;
    let resolver = |_: &str| arg_type.clone();
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        "$id",
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string())
}

/// A condition naming a class is decided by the class hierarchy: a scalar
/// can never satisfy it, and a class that implements the named interface
/// always does.
#[test]
fn class_condition_is_decided_by_the_resolved_argument_type() {
    assert_eq!(
        resolve_find(Some(PhpType::int())).as_deref(),
        Some("Order|null")
    );
    assert_eq!(
        resolve_find(Some(PhpType::named(atom("Collection")))).as_deref(),
        Some("Collection")
    );
    // A class that does not implement the interface still leaves both
    // branches open: a subclass of it may implement it.
    assert_eq!(
        resolve_find(Some(PhpType::named(atom("Order")))).as_deref(),
        Some("Collection|Order|null")
    );
    // An argument whose type says nothing leaves both branches open.
    assert_eq!(
        resolve_find(Some(PhpType::mixed())).as_deref(),
        Some("Collection|Order|null")
    );
}

/// Resolve a `tap`-shaped `is null` conditional against an argument of the
/// given resolved type.
fn resolve_is_null(text_args: &str, arg_type: Option<PhpType>) -> Option<String> {
    let cond = PhpType::parse("($callback is null ? Proxy : Value)");
    let params = [param_with_default("$callback", "null")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let resolver = |_: &str| arg_type.clone();
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        text_args,
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string())
}

/// An `is null` condition follows the argument's type rather than its mere
/// presence, so an argument that may be null leaves both branches open.
#[test]
fn is_null_condition_follows_the_resolved_argument_type() {
    assert_eq!(resolve_is_null("", None).as_deref(), Some("Proxy"));
    assert_eq!(resolve_is_null("null", None).as_deref(), Some("Proxy"));
    assert_eq!(
        resolve_is_null("$callback", Some(PhpType::named(atom("Closure")))).as_deref(),
        Some("Value")
    );
    assert_eq!(
        resolve_is_null("$name", Some(PhpType::nullable(PhpType::string()))).as_deref(),
        Some("Proxy|Value")
    );
}

/// `is not null` takes the branch its negation names, rather than reading
/// as the un-negated condition.
#[test]
fn negated_null_condition_swaps_its_branches() {
    let cond = PhpType::parse("($callback is not null ? Value : Proxy)");
    let params = [param_with_default("$callback", "null")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let tpl = TemplateContext::with_params(&[]);
    let resolve = |text_args: &str| {
        resolve_conditional_with_text_args_and_defaults(
            &cond,
            &params,
            text_args,
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };
    assert_eq!(resolve("null").as_deref(), Some("Proxy"));
    assert_eq!(resolve("$fn").as_deref(), Some("Value"));
}

/// A value condition is refuted by an argument of another kind entirely:
/// `null` is not the string `'array'`, so spatie's `Data::collect()` picks
/// its collection branch rather than unioning every branch it has.
#[test]
fn value_condition_is_refuted_by_another_kind_of_argument() {
    let cond = PhpType::parse("($into is 'array' ? array<Data> : Collection)");
    let params = [param("$items"), param_with_default("$into", "null")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let resolver = |_: &str| Some(PhpType::null());
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    let resolve = |text_args: &str| {
        resolve_conditional_with_text_args_and_defaults(
            &cond,
            &params,
            text_args,
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };
    assert_eq!(resolve("$rows").as_deref(), Some("Collection"));
    assert_eq!(resolve("$rows, 'array'").as_deref(), Some("array<Data>"));
}

/// A condition keyed on a `@template` parameter is decided against the
/// argument that binds it, not against the first parameter.
#[test]
fn template_subject_is_decided_through_its_parameter_binding() {
    let cond = PhpType::parse("(B is true ? Sync : Async)");
    let params = [param("$id"), param_with_default("$wait", "true")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let bindings = [(atom("B"), atom("$wait"))];
    let tpl = TemplateContext {
        defaults: None,
        params: &[atom("B")],
        bindings: &bindings,
        arg_type_resolver: None,
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    let resolve = |text_args: &str| {
        resolve_conditional_with_text_args_and_defaults(
            &cond,
            &params,
            text_args,
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };
    assert_eq!(resolve("$id").as_deref(), Some("Sync"));
    assert_eq!(resolve("$id, false").as_deref(), Some("Async"));
}

/// Decide `$args is <condition>` for an argument of type `arg`.
fn shape_condition(arg: &str, condition: &str) -> Option<bool> {
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    type_condition_result(&PhpType::parse(arg), &PhpType::parse(condition), loader)
}

/// An array-shape condition is decided key by key: a key the argument holds
/// with another value, or lacks while the condition requires it, refutes it.
#[test]
fn array_shape_condition_compares_the_keys_it_names() {
    let cond = "array{fields: 'count', ...}";
    assert_eq!(shape_condition("array{fields: 'count'}", cond), Some(true));
    assert_eq!(
        shape_condition("array{fields: 'count', number: 5}", cond),
        Some(true)
    );
    assert_eq!(shape_condition("array{fields: 'names'}", cond), Some(false));
    assert_eq!(shape_condition("array{number: 5}", cond), Some(false));
    assert_eq!(shape_condition("array{}", cond), Some(false));
    assert_eq!(shape_condition("string", cond), Some(false));
}

/// A key the argument may lack, a value it does not pin down, or an array
/// whose keys are not known one by one leaves the condition open.
#[test]
fn array_shape_condition_stays_open_without_proof() {
    let cond = "array{fields: 'count', ...}";
    assert_eq!(shape_condition("array{fields?: 'count'}", cond), None);
    assert_eq!(shape_condition("array{fields: string}", cond), None);
    assert_eq!(shape_condition("array{number: 5, ...}", cond), None);
    assert_eq!(shape_condition("array<string, mixed>", cond), None);
    assert_eq!(shape_condition("array", cond), None);
    // A value outside the condition's refutes it whether or not the key
    // turns out to be there.
    assert_eq!(
        shape_condition("array{fields?: 'names'}", cond),
        Some(false)
    );
}

/// A condition's optional key only constrains the value when the key is
/// there, and a sealed condition admits no key it does not list.
#[test]
fn array_shape_condition_optional_and_sealed_keys() {
    assert_eq!(
        shape_condition("array{}", "array{echo?: false, ...}"),
        Some(true)
    );
    assert_eq!(
        shape_condition("array{echo: true}", "array{echo?: false, ...}"),
        Some(false)
    );
    assert_eq!(
        shape_condition("array{echo?: true}", "array{echo?: false, ...}"),
        None
    );
    assert_eq!(
        shape_condition("array{exit: false, code: 1}", "array{exit: false}"),
        Some(false)
    );
    assert_eq!(
        shape_condition("array{exit: false, code?: 1}", "array{exit: false}"),
        None
    );
    assert_eq!(
        shape_condition("array{echo: true}", "array{echo: false|0, ...}"),
        Some(false)
    );
    assert_eq!(
        shape_condition("array{echo: 0}", "array{echo: false|0, ...}"),
        Some(true)
    );
}

/// An entry written without a key has the integer key PHP gives it.
#[test]
fn array_shape_condition_numbers_positional_entries() {
    assert_eq!(shape_condition("array{'b', 2}", "array{}"), Some(false));
    assert_eq!(
        shape_condition("array{'b', 2}", "array{string, int}"),
        Some(true)
    );
    assert_eq!(
        shape_condition("array{'b', 2}", "array{0: string, 1: int}"),
        Some(true)
    );
    assert_eq!(
        shape_condition("array{'b', 2}", "array{int, int}"),
        Some(false)
    );
    assert_eq!(
        shape_condition("array{'b'}", "array{string, int}"),
        Some(false)
    );
    assert_eq!(
        shape_condition("array{5: 'a', 6: 'b'}", "array{5: string, string}"),
        Some(true)
    );
}

/// Only an array that promises an entry is never `array{}`.
#[test]
fn empty_shape_condition_is_refuted_by_a_non_empty_array() {
    assert_eq!(shape_condition("array{}", "array{}"), Some(true));
    assert_eq!(
        shape_condition("non-empty-array<string, int>", "array{}"),
        Some(false)
    );
    assert_eq!(
        shape_condition("non-empty-list<int>", "array{}"),
        Some(false)
    );
    assert_eq!(
        shape_condition("array{a: int, ...}", "array{}"),
        Some(false)
    );
    assert_eq!(shape_condition("array{a?: int}", "array{}"), None);
    assert_eq!(shape_condition("list<int>", "array{}"), None);
    assert_eq!(shape_condition("array", "array{}"), None);
}

/// An array literal argument is judged by the keys it holds, and an omitted
/// one by its declared default.
#[test]
fn array_shape_condition_from_argument_text() {
    let resolve = |text_args: &str, arg_ty: Option<&str>| {
        let cond = PhpType::parse("($args is array{fields: 'count', ...} ? int : string)");
        let params = [param_with_default("$args", "''")];
        let loader: &ResolvedClassLoader<'_> = &|_| None;
        let resolver = |_: &str| arg_ty.map(PhpType::parse);
        let tpl = TemplateContext {
            defaults: None,
            params: &[],
            bindings: &[],
            arg_type_resolver: Some(&resolver),
            default_type_resolver: None,
            this_type: None,
            subs: None,
        };
        resolve_conditional_with_text_args_and_defaults(
            &cond,
            &params,
            text_args,
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };
    assert_eq!(
        resolve("['fields' => 'names']", Some("array{fields: 'names'}")).as_deref(),
        Some("string")
    );
    assert_eq!(
        resolve("['fields' => 'count']", Some("array{fields: 'count'}")).as_deref(),
        Some("int")
    );
    assert_eq!(resolve("[]", None).as_deref(), Some("string"));
    assert_eq!(resolve("array()", None).as_deref(), Some("string"));
    assert_eq!(resolve("", None).as_deref(), Some("string"));
    assert_eq!(
        resolve("$args", Some("array")).as_deref(),
        Some("int|string")
    );
}

/// An undecided call between a `void` branch and a `never` branch may still
/// return, so it is read as `void` rather than `never`.
#[test]
fn undecided_void_or_never_is_not_never() {
    let cond = PhpType::parse("($args is array{exit: false, ...} ? void : never)");
    let params = [param_with_default("$args", "array()")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let resolver = |_: &str| Some(PhpType::parse("array"));
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    let resolve = |text_args: &str| {
        resolve_conditional_with_text_args_and_defaults(
            &cond,
            &params,
            text_args,
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };
    assert_eq!(resolve("$args").as_deref(), Some("void"));
    assert_eq!(resolve("").as_deref(), Some("never"));
}

/// A `void` branch is the call's type like any other, decided or beside the
/// other branch when the condition is open.
#[test]
fn void_branch_is_kept() {
    let cond = PhpType::parse("($display is true ? void : string)");
    let params = [param_with_default("$display", "true")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let resolver = |text: &str| (text == "$echo").then(|| PhpType::parse("bool"));
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: None,
    };
    let resolve = |text_args: &str| {
        resolve_conditional_with_text_args_and_defaults(
            &cond,
            &params,
            text_args,
            None,
            ConditionalClassContext::default(),
            loader,
            &tpl,
        )
        .map(|t| t.to_string())
    };
    assert_eq!(resolve("").as_deref(), Some("void"));
    assert_eq!(resolve("true").as_deref(), Some("void"));
    assert_eq!(resolve("false").as_deref(), Some("string"));
    assert_eq!(resolve("$echo").as_deref(), Some("void|string"));
    assert_eq!(
        resolve_conditional_without_args(&cond, &params).map(|t| t.to_string()),
        Some("void".to_string())
    );
}

/// A union argument is judged member by member against the whole of a union
/// condition, so each member may satisfy a different one of its members.
#[test]
fn union_argument_against_union_condition() {
    assert_eq!(shape_condition("''|null", "null|''"), Some(true));
    assert_eq!(shape_condition("?string", "string|null"), Some(true));
    assert_eq!(shape_condition("int|null", "string|null"), None);
    assert_eq!(shape_condition("int|float", "string|null"), Some(false));
    assert_eq!(
        shape_condition("array{id: ''|null}", "array{id: null|'', ...}"),
        Some(true)
    );
}

/// Resolve a `get_term_by()`-style return type, whose conditional on
/// `$output` sits inside a union, against `text_args`.
fn resolve_term_by(return_type: &str, text_args: &str) -> Option<String> {
    let ty = PhpType::parse(return_type);
    let params = [param("$field"), param_with_default("$output", "'OBJECT'")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let tpl = TemplateContext::with_params(&[]);
    resolve_conditional_with_text_args_and_defaults(
        &ty,
        &params,
        text_args,
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string())
}

/// A conditional that is one member of a union is decided like one that is
/// the whole type, and its branch merges with the members around it.
#[test]
fn conditional_inside_union_is_decided() {
    let ty = "false|($output is 'ARRAY_A' ? array<string, int> : ($output is 'ARRAY_N' ? list<int> : WP_Term))";
    assert_eq!(
        resolve_term_by(ty, "'id', 'ARRAY_A'").as_deref(),
        Some("false|array<string, int>")
    );
    assert_eq!(
        resolve_term_by(ty, "'id'").as_deref(),
        Some("false|WP_Term")
    );
    assert_eq!(
        resolve_conditional_without_args_and_defaults(
            &PhpType::parse(ty),
            &[param("$field"), param_with_default("$output", "'ARRAY_N'")],
            None,
            None,
        )
        .map(|t| t.to_string())
        .as_deref(),
        Some("false|list<int>")
    );
}

/// The decided branch of a conditional inside an intersection or a generic
/// argument takes its place there.
#[test]
fn conditional_inside_intersection_and_generic_is_decided() {
    assert_eq!(
        resolve_term_by(
            "($output is 'OBJECT' ? numeric-string : string)&non-falsy-string",
            "'id'"
        )
        .as_deref(),
        Some("numeric-string&non-falsy-string")
    );
    assert_eq!(
        resolve_term_by(
            "array<int, ($output is 'OBJECT' ? WP_Term : string)>",
            "'id', 'ARRAY_A'"
        )
        .as_deref(),
        Some("array<int, string>")
    );
}

/// An integer condition is decided by the ranges the argument and the
/// condition cover.
#[test]
fn int_range_condition_compares_ranges() {
    let cond = "int<min, 0>";
    assert_eq!(shape_condition("0", cond), Some(true));
    assert_eq!(shape_condition("-1", cond), Some(true));
    assert_eq!(shape_condition("non-positive-int", cond), Some(true));
    assert_eq!(shape_condition("int<-5, -1>", cond), Some(true));
    assert_eq!(shape_condition("1", cond), Some(false));
    assert_eq!(shape_condition("positive-int", cond), Some(false));
    assert_eq!(shape_condition("int<0, max>", cond), None);
    assert_eq!(shape_condition("int", cond), None);
    // A value condition is refuted by a range that leaves the value out.
    assert_eq!(shape_condition("int<1, max>", "0"), Some(false));
    assert_eq!(shape_condition("int<0, max>", "0"), None);
}

/// `array-key` is `int|string` on either side of a condition.
#[test]
fn array_key_condition_is_int_or_string() {
    assert_eq!(shape_condition("string", "array-key"), Some(true));
    assert_eq!(shape_condition("int<0, max>", "array-key"), Some(true));
    assert_eq!(shape_condition("float", "array-key"), Some(false));
    assert_eq!(shape_condition("array-key", "string"), None);
    assert_eq!(shape_condition("array-key", "int|string"), Some(true));
}

/// An `iterable` may be an array or a `Traversable`, so only `iterable`
/// itself settles a condition on it.
#[test]
fn iterable_argument_is_an_array_or_a_traversable() {
    assert_eq!(shape_condition("iterable", "array"), None);
    assert_eq!(
        shape_condition("iterable<int, string>", "array<array-key, mixed>"),
        None
    );
    assert_eq!(shape_condition("iterable", "string"), Some(false));
    assert_eq!(shape_condition("iterable", "iterable"), Some(true));
    assert_eq!(shape_condition("array", "iterable"), Some(true));
}

/// A refined string condition is checked against a literal's value, and
/// holds for a refined argument whose refinements imply it.
#[test]
fn refined_string_condition() {
    assert_eq!(shape_condition("'foo'", "non-falsy-string"), Some(true));
    assert_eq!(shape_condition("'0'", "non-falsy-string"), Some(false));
    assert_eq!(shape_condition("''", "non-empty-string"), Some(false));
    assert_eq!(shape_condition("'Foo'", "lowercase-string"), Some(false));
    assert_eq!(shape_condition("''", "lowercase-string"), Some(true));
    assert_eq!(shape_condition("'12'", "numeric-string"), Some(true));
    assert_eq!(
        shape_condition("lowercase-string", "lowercase-string"),
        Some(true)
    );
    assert_eq!(
        shape_condition("lowercase-string&non-falsy-string", "non-empty-string"),
        Some(true)
    );
    assert_eq!(
        shape_condition("numeric-string", "non-empty-string"),
        Some(true)
    );
    assert_eq!(shape_condition("string", "non-falsy-string"), None);
    assert_eq!(
        shape_condition("non-empty-string", "non-falsy-string"),
        None
    );
    // A string refinement that leaves a value out refutes it.
    assert_eq!(shape_condition("non-empty-string", "''"), Some(false));
    // Another category entirely is ruled out.
    assert_eq!(shape_condition("array", "non-empty-string"), Some(false));
    assert_eq!(shape_condition("resource", "string"), Some(false));
    assert_eq!(shape_condition("object", "string"), Some(false));
}

/// `scalar`, `numeric` and `empty` take values from several categories.
#[test]
fn cross_category_keyword_conditions() {
    assert_eq!(shape_condition("'a'", "scalar"), Some(true));
    assert_eq!(shape_condition("1", "scalar"), Some(true));
    assert_eq!(shape_condition("true", "scalar"), Some(true));
    assert_eq!(shape_condition("array", "scalar"), Some(false));
    assert_eq!(shape_condition("null", "scalar"), Some(false));

    assert_eq!(shape_condition("int", "numeric"), Some(true));
    assert_eq!(shape_condition("'1.5'", "numeric"), Some(true));
    assert_eq!(shape_condition("numeric-string", "numeric"), Some(true));
    assert_eq!(shape_condition("'abc'", "numeric"), Some(false));
    assert_eq!(shape_condition("string", "numeric"), None);
    assert_eq!(shape_condition("bool", "numeric"), Some(false));

    assert_eq!(shape_condition("''", "empty"), Some(true));
    assert_eq!(shape_condition("'0'", "empty"), Some(true));
    assert_eq!(shape_condition("0", "empty"), Some(true));
    assert_eq!(shape_condition("null", "empty"), Some(true));
    assert_eq!(shape_condition("array{}", "empty"), Some(true));
    assert_eq!(shape_condition("'a'", "empty"), Some(false));
    assert_eq!(shape_condition("positive-int", "empty"), Some(false));
    assert_eq!(shape_condition("non-falsy-string", "empty"), Some(false));
    assert_eq!(
        shape_condition("lowercase-string&non-falsy-string", "empty"),
        Some(false)
    );
    assert_eq!(shape_condition("resource", "empty"), Some(false));
    assert_eq!(shape_condition("string", "empty"), None);
    assert_eq!(shape_condition("int<0, max>", "empty"), None);
    assert_eq!(shape_condition("array", "empty"), None);
}

/// `array<K, V>` asks about the array's key and value types as well.
#[test]
fn array_condition_compares_keys_and_values() {
    let cond = "array<int, mixed>";
    assert_eq!(shape_condition("list<string>", cond), Some(true));
    assert_eq!(shape_condition("array{'a', 'b'}", cond), Some(true));
    assert_eq!(shape_condition("array{}", cond), Some(true));
    assert_eq!(shape_condition("array<string, string>", cond), Some(false));
    assert_eq!(shape_condition("array{key: 'value'}", cond), Some(false));
    assert_eq!(shape_condition("array{0: 'a', key: 'b'}", cond), None);
    assert_eq!(shape_condition("array", cond), None);
    assert_eq!(
        shape_condition("array<int, string>", "array<int, int>"),
        Some(false)
    );
    assert_eq!(shape_condition("list<int>", "array<int>"), Some(true));
}

/// Resolve `return_type` against `text_args` with [`eloquent_loader`]
/// answering for the classes it names.
fn resolve_with_classes(return_type: &str, text_args: &str) -> Option<String> {
    let ty = PhpType::parse(return_type);
    let params = [param("$id"), param_with_default("$output", "'OBJECT'")];
    let loader: &ResolvedClassLoader<'_> = &eloquent_loader;
    let tpl = TemplateContext::with_params(&[]);
    resolve_conditional_with_text_args_and_defaults(
        &ty,
        &params,
        text_args,
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string())
}

/// Two decided conditionals intersected keep only the values both sides
/// share: equal members meet in themselves, a narrower member in itself,
/// and a pair no value satisfies drops out.
#[test]
fn intersection_of_decided_unions_is_met() {
    let ty = "($id is int ? array<array-key, mixed>|Order : array<array-key, mixed>|Order|Model|null) \
              & ($output is 'ARRAY_A' ? array<string, mixed>|Model|null : Order|Model|null)";
    assert_eq!(resolve_with_classes(ty, "1").as_deref(), Some("Order"));
    assert_eq!(
        resolve_with_classes(ty, "1, 'ARRAY_A'").as_deref(),
        Some("array<string, mixed>|Order")
    );
    assert_eq!(
        resolve_with_classes(ty, "'x'").as_deref(),
        Some("Order|Model|null")
    );
    // `Collection` and `Model` are unrelated classes, so no value is both.
    assert_eq!(
        resolve_with_classes(
            "($output is 'OBJECT' ? Collection|string : int) & (Model|string)",
            "1"
        )
        .as_deref(),
        Some("string")
    );
    // A name no class answers to may be an unbound template, so it is not
    // ruled out beside a scalar.
    assert_eq!(
        resolve_with_classes("($output is 'OBJECT' ? T|null : int) & (string|null)", "1")
            .as_deref(),
        Some("(T&string)|null")
    );
}

/// Two plain arrays share the values both allow, entry by entry, and an
/// array that leaves its keys open (`array<V>`, `V[]`) does not narrow the
/// keys of the other.
#[test]
fn arrays_meet_entry_by_entry() {
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let met = |a: &str, b: &str| {
        meet_arrays(&PhpType::parse(a), &PhpType::parse(b), loader)
            .flatten()
            .map(|ty| ty.to_string())
    };
    assert_eq!(
        met("array<int>", "non-empty-array<mixed>").as_deref(),
        Some("non-empty-array<int>")
    );
    assert_eq!(
        met("int[]", "non-empty-array<mixed>").as_deref(),
        Some("non-empty-array<int>")
    );
    assert_eq!(
        met("array<int>", "array<string, mixed>").as_deref(),
        Some("array<string, int>")
    );
    assert_eq!(
        met("list<mixed>", "array<int<0, max>>").as_deref(),
        Some("list<int<0, max>>")
    );
}

/// Resolve `conditional` for a call binding the template `T` (from
/// `$value`) to `bound_to`, held to `of` bound `bound` when given.
fn resolve_over_template(conditional: &str, bound_to: &str, bound: Option<&str>) -> Option<String> {
    let cond = PhpType::parse(conditional);
    let params = [param("$value")];
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    let template = [crate::atom::atom("T")];
    let bindings = [(crate::atom::atom("T"), crate::atom::atom("$value"))];
    let mut bounds = crate::atom::AtomMap::default();
    if let Some(bound) = bound {
        bounds.insert(crate::atom::atom("T"), PhpType::parse(bound));
    }
    let subs = template_subs_within_bounds(
        HashMap::from([("T".to_string(), PhpType::parse(bound_to))]),
        &bounds,
        loader,
    );
    let resolver = |_: &str| Some(PhpType::parse(bound_to));
    let tpl = TemplateContext {
        defaults: None,
        params: &template,
        bindings: &bindings,
        arg_type_resolver: Some(&resolver),
        default_type_resolver: None,
        this_type: None,
        subs: Some(&subs),
    };
    resolve_conditional_with_text_args_and_defaults(
        &cond,
        &params,
        "$value",
        None,
        ConditionalClassContext::default(),
        loader,
        &tpl,
    )
    .map(|t| t.to_string())
}

/// The branch a condition on a template picks narrows the template: a
/// `string` that is a `non-falsy-string` in the then branch is that there,
/// and one that is not `''` in the else branch is a `non-empty-string`.
#[test]
fn condition_on_template_narrows_it_in_each_branch() {
    assert_eq!(
        resolve_over_template("(T is non-falsy-string ? T|false : false)", "string", None)
            .as_deref(),
        Some("non-falsy-string|false")
    );
    assert_eq!(
        resolve_over_template("(T is numeric|'' ? false : T|false)", "string", None).as_deref(),
        Some("false|non-empty-string")
    );
}

/// A binding its bound does not admit leaves the template its bound, so a
/// `mixed` argument for `T of bool|string|int` is judged as that union.
#[test]
fn template_bound_to_a_wider_argument_is_held_to_its_bound() {
    assert_eq!(
        resolve_over_template(
            "(T is bool ? T : (T is ''|'0'|0 ? false : true))",
            "mixed",
            Some("bool|string|int"),
        )
        .as_deref(),
        Some("bool")
    );
}

/// `$value is T` holds for an argument that is what `T` was bound to.
#[test]
fn argument_tested_against_its_own_template_holds() {
    assert_eq!(
        resolve_over_template(
            "($value is T ? T : int<0, max>)",
            "int<1, max>",
            Some("int<0, max>")
        )
        .as_deref(),
        Some("int<1, max>")
    );
}

/// A condition on `value-of<T>` or `key-of<T>` is judged against the values
/// or keys of what `T` was bound to, and a value that is no array has none.
#[test]
fn condition_on_type_operator_looks_through_it() {
    let values = "(value-of<T> is string ? 'strings' : 'other')";
    assert_eq!(
        resolve_over_template(values, "array{a: 'x'}", None).as_deref(),
        Some("'strings'")
    );
    assert_eq!(
        resolve_over_template(values, "'x'", None).as_deref(),
        Some("'other'")
    );
    assert_eq!(
        resolve_over_template(
            "(key-of<T> is int ? 'ints' : 'other')",
            "list<string>",
            None
        )
        .as_deref(),
        Some("'ints'")
    );
}

/// What [`meet_shapes`] makes of two shapes written as PHPDoc.
fn shapes_meet(a: &str, b: &str) -> Option<Option<String>> {
    let loader: &ResolvedClassLoader<'_> = &|_| None;
    meet_shapes(&PhpType::parse(a), &PhpType::parse(b), loader)
        .map(|met| met.map(|ty| ty.to_string()))
}

#[test]
fn two_shapes_meet_entry_by_entry() {
    assert_eq!(
        shapes_meet(
            "array{string, string}",
            "array{0?: non-falsy-string, 1?: non-falsy-string}"
        ),
        Some(Some(
            "array{non-falsy-string, non-falsy-string}".to_string()
        ))
    );
    assert_eq!(
        shapes_meet("array{a: int, b?: string}", "array{a: int|string}"),
        Some(Some("array{a: int}".to_string()))
    );
}

#[test]
fn shapes_that_require_what_the_other_cannot_hold_share_nothing() {
    assert_eq!(shapes_meet("array{a: int}", "array{b: int}"), Some(None));
    assert_eq!(shapes_meet("array{a: int}", "array{a: string}"), Some(None));
}

#[test]
fn a_list_that_loses_an_entry_from_its_start_is_no_longer_a_list() {
    assert_eq!(
        shapes_meet("list{0?: int, 1?: int}", "array{1: int}"),
        Some(Some("array{1: int}".to_string()))
    );
}

#[test]
fn a_shape_against_a_generic_array_is_left_to_another_rule() {
    assert_eq!(shapes_meet("array{a: int}", "array<string, int>"), None);
}

/// Resolve `($b is null ? null : string)` for a call to `f($a = null, $b =
/// null, ...$rest)`, where `$known`, `$maybe` and `$list` hold arrays.
fn resolve_spread(condition: &str, text_args: &str) -> Option<String> {
    let mut rest = param("$rest");
    rest.is_variadic = true;
    rest.is_required = false;
    let params = [
        param_with_default("$a", "null"),
        param_with_default("$b", "null"),
        rest,
    ];
    let resolver = |text: &str| {
        Some(PhpType::parse(match text.trim() {
            "null" => "null",
            "[]" => "array{}",
            "$one" => "array{'x'}",
            "$known" => "array{'x', 'y'}",
            "$three" => "array{'x', 'y', 'z'}",
            "$named" => "array{b: 'y'}",
            "$nullable" => "array{'x', null}",
            "$optional" => "array{0: 'x', 1?: 'y'}",
            "$either" => "array{'x', 'y'}|array{'x', 'z'}",
            "$list" => "list<string>",
            _ => return None,
        }))
    };
    let default_resolver = |text: &str, _: Option<&str>| resolver(text);
    let tpl = TemplateContext {
        arg_type_resolver: Some(&resolver),
        default_type_resolver: Some(&default_resolver),
        ..TemplateContext::with_params(&[])
    };
    resolve_conditional_with_text_args_and_defaults(
        &PhpType::parse(condition),
        &params,
        text_args,
        None,
        ConditionalClassContext::default(),
        &|_| None,
        &tpl,
    )
    .map(|ty| ty.to_string())
}

#[test]
fn an_unpacked_shape_hands_each_parameter_its_entry() {
    let on_b = |args: &str| resolve_spread("($b is null ? int : string)", args);
    for args in [
        "...$known",
        "...$named",
        "...$either",
        "'x', ...$one",
        "...$one, ...$one",
        "...[], ...$known",
        "...$one, b: 'y'",
    ] {
        assert_eq!(on_b(args).as_deref(), Some("string"), "{args}");
    }
    for args in ["...$one", "...[]", "...$nullable", "'x', ...[]"] {
        assert_eq!(on_b(args).as_deref(), Some("int"), "{args}");
    }
    assert_eq!(
        resolve_spread("($b is 'y' ? int : string)", "...$known").as_deref(),
        Some("int")
    );
}

#[test]
fn an_unpacked_array_that_may_stop_short_leaves_the_condition_open() {
    for args in [
        "...$optional",
        "...$list",
        "...$unknown",
        "...$list, ...$one",
    ] {
        assert_eq!(
            resolve_spread("($b is null ? int : string)", args).as_deref(),
            Some("int|string"),
            "{args}"
        );
    }
}

/// Subject text writes `...` for an argument it has no text for, which says
/// it was passed but nothing of its type.
#[test]
fn an_elided_argument_is_only_known_not_to_be_null() {
    assert_eq!(
        resolve_spread("($a is null ? int : string)", "...").as_deref(),
        Some("string")
    );
    assert_eq!(
        resolve_spread("($a is string ? int : string)", "...").as_deref(),
        Some("int|string")
    );
}

#[test]
fn a_variadic_parameter_is_empty_only_when_the_unpacked_array_stops_short() {
    let on_rest = |args: &str| resolve_spread("($rest is null ? int : string)", args);
    assert_eq!(on_rest("...$known").as_deref(), Some("int"));
    assert_eq!(on_rest("'x', 'y', ...[]").as_deref(), Some("int"));
    assert_eq!(on_rest("'x', 'y', ...$list").as_deref(), Some("string"));
    assert_eq!(on_rest("...$list").as_deref(), Some("int|string"));
}
