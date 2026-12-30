//! Return types Magento's docblocks leave wider than the call.
//!
//! The object manager's `get()` and `create()` return `mixed`, and the unit
//! test helper's `getObject()` returns `object`, but each builds the class it
//! is named. Each becomes generic over that class string. A name that is not
//! a class string (a virtual type, a string built at runtime) binds nothing,
//! so the call returns an `object`, which is all each promises.
//!
//! `ResultFactory::create()` returns `ResultInterface`, but the `TYPE_*`
//! constant it is given picks the class. It gets a conditional return on
//! the constant's value, and any other value keeps the interface, since
//! `di.xml` may map more names.
//!
//! The admin area's `di.xml` (`Magento_Backend`'s) maps the redirect, page,
//! and forward results to the backend's own subclasses, so those three are
//! templates of `ResultFactory`, bounded by and defaulting to the
//! framework's classes. An admin action extends the backend's
//! `AbstractAction`, which only ever runs in the admin area and is built
//! with the backend's action context. The framework's `AbstractAction` is
//! made generic over its two result factories, and the backend's binds them
//! to what the admin area hands it.
//!
//! The rest port the corrected copies of core classes PHPStan's Magento
//! extension ships, and the `@template`s core's development branch has
//! added since the releases. `Zend_Db_Select`'s fluent methods declare
//! `Zend_Db_Select` and return `$this`, so a chain on Magento's `Select`
//! keeps its class. The escaper returns an array of strings for an array
//! and a string otherwise, and it, the message manager, and a message take
//! a `Phrase` (what `__()` returns) where they declare `string`, since each
//! casts it, as do a page title and the admin area's breadcrumbs.
//! A GraphQL resolver's `$context` is the GraphQL module's context, which
//! is what Magento passes it.
//! `StoreInterface` gains the `getBaseUrl()` its one implementation has,
//! and `ButtonList::update()` takes any value. A layout's `createBlock()`,
//! `addBlock()`, and `getBlockSingleton()` and a template's `helper()`
//! return the class they are named.
//!
//! Each correction is keyed on the exact FQN, and leaves alone a
//! declaration that no longer looks the way it is corrected for.

use std::sync::Arc;

use crate::atom::atom;
use crate::php_type::{PhpType, TypeKind, UndecidedReading};
use crate::types::{ClassInfo, MethodInfo, ParameterInfo};

use super::classes::{method_index, update_method_at};

/// The template the object manager's methods bind from the class string.
const TEMPLATE: &str = "TObject";

const RESULT_INTERFACE: &str = "Magento\\Framework\\Controller\\ResultInterface";

/// What `ResultFactory::create()` builds for each `TYPE_*` value.
const RESULT_TYPES: &[(&str, &str)] = &[
    ("json", "Magento\\Framework\\Controller\\Result\\Json"),
    ("raw", "Magento\\Framework\\Controller\\Result\\Raw"),
    (
        "redirect",
        "Magento\\Framework\\Controller\\Result\\Redirect",
    ),
    ("forward", "Magento\\Framework\\Controller\\Result\\Forward"),
    ("layout", "Magento\\Framework\\View\\Result\\Layout"),
    ("page", "Magento\\Framework\\View\\Result\\Page"),
];

/// The `TYPE_*` values an area's `di.xml` maps to subclasses of the class
/// [`RESULT_TYPES`] gives them, each with the template of
/// `ResultFactory` that stands for it, in template order.
const RESULT_TEMPLATES: &[(&str, &str)] = &[
    ("redirect", "TRedirect"),
    ("page", "TPage"),
    ("forward", "TForward"),
];

const RESULT_FACTORY: &str = "Magento\\Framework\\Controller\\ResultFactory";

/// What `Magento_Backend`'s `etc/adminhtml/di.xml` maps each of
/// [`RESULT_TEMPLATES`] to, in the same order.
const BACKEND_RESULTS: [&str; 3] = [
    "Magento\\Backend\\Model\\View\\Result\\Redirect",
    "Magento\\Backend\\Model\\View\\Result\\Page",
    "Magento\\Backend\\Model\\View\\Result\\Forward",
];

/// The redirect factory the backend's action context hands an admin action.
const BACKEND_REDIRECT_FACTORY: &str = "Magento\\Backend\\Model\\View\\Result\\RedirectFactory";

const FRAMEWORK_ABSTRACT_ACTION: &str = "Magento\\Framework\\App\\Action\\AbstractAction";
const FRAMEWORK_ACTION: &str = "Magento\\Framework\\App\\Action\\Action";

/// The result factories of the framework's `AbstractAction`: each property,
/// the class it declares, and the template that stands for it, in template
/// order.
const ACTION_FACTORIES: [(&str, &str, &str); 2] = [
    ("resultFactory", RESULT_FACTORY, "TResultFactory"),
    (
        "resultRedirectFactory",
        "Magento\\Framework\\Controller\\Result\\RedirectFactory",
        "TRedirectFactory",
    ),
];

const DATA_COLLECTION: &str = "Magento\\Framework\\Data\\Collection";

/// Correct the return types of Magento's classes; `false` for any other
/// class.
pub(super) fn patch(class: &mut ClassInfo) -> bool {
    match class.fqn().as_str() {
        "Magento\\Framework\\ObjectManagerInterface"
        | "Magento\\Framework\\ObjectManager\\ObjectManager" => {
            make_generic(class, "get", "$type", None);
            make_generic(class, "create", "$type", None);
        }
        "Magento\\Framework\\TestFramework\\Unit\\Helper\\ObjectManager" => {
            make_generic(class, "getObject", "$className", Some("object"));
            patch_collection_mock(class);
        }
        RESULT_FACTORY => patch_result_factory(class),
        FRAMEWORK_ABSTRACT_ACTION => patch_framework_action(class),
        FRAMEWORK_ACTION => patch_framework_action_subclass(class),
        "Magento\\Backend\\App\\AbstractAction" => {
            patch_backend_action(class);
            accept_stringable(class, "_addBreadcrumb", "$label");
            accept_stringable(class, "_addBreadcrumb", "$title");
        }
        ZEND_DB_SELECT => patch_fluent_select(class),
        "Magento\\Framework\\Escaper" => patch_escaper(class),
        "Magento\\Framework\\Message\\ManagerInterface"
        | "Magento\\Framework\\Message\\Manager" => {
            for method in MESSAGE_ADDERS {
                accept_stringable(class, method, "$message");
            }
            accept_stringable(class, "addException", "$alternativeText");
            accept_stringable(class, "addExceptionMessage", "$alternativeText");
        }
        "Magento\\Framework\\Message\\MessageInterface"
        | "Magento\\Framework\\Message\\AbstractMessage" => {
            accept_stringable(class, "setText", "$text");
        }
        "Magento\\Framework\\View\\Page\\Title" => {
            accept_stringable(class, "set", "$title");
            accept_stringable(class, "append", "$suffix");
            accept_stringable(class, "prepend", "$prefix");
        }
        "Magento\\Backend\\Block\\Widget" => {
            accept_stringable(class, "_addBreadcrumb", "$label");
            accept_stringable(class, "_addBreadcrumb", "$title");
        }
        "Magento\\Backend\\Model\\View\\Result\\Page" => {
            accept_stringable(class, "addBreadcrumb", "$label");
            accept_stringable(class, "addBreadcrumb", "$title");
        }
        "Magento\\Store\\Api\\Data\\StoreInterface" => add_method(
            class,
            "getBaseUrl",
            &[
                (
                    "$type",
                    "string",
                    "\\Magento\\Framework\\UrlInterface::URL_TYPE_LINK",
                ),
                ("$secure", "bool|null", "null"),
            ],
            "string",
        ),
        "Magento\\Backend\\Block\\Widget\\Button\\ButtonList" => patch_button_update(class),
        "Magento\\Framework\\GraphQl\\Query\\ResolverInterface" => patch_resolver_context(class),
        "Magento\\Framework\\View\\LayoutInterface" => {
            patch_block_factories(class, BLOCK_INTERFACE);
        }
        "Magento\\Framework\\View\\Layout" => patch_block_factories(class, ABSTRACT_BLOCK),
        "Magento\\Framework\\View\\TemplateEngine\\Php" => {
            make_named_generic(
                class,
                "helper",
                "$className",
                ABSTRACT_HELPER,
                &[ABSTRACT_HELPER],
            );
        }
        _ => return false,
    }
    true
}

const ZEND_DB_SELECT: &str = "Zend_Db_Select";

/// `Zend_Db_Select`'s fluent methods declare the class and return `$this`,
/// so Magento's `Select` loses its own methods after the first call.
///
/// Every method that declares exactly `Zend_Db_Select` returns `$this`
/// (directly or through `_join()`), so each becomes `static`.
fn patch_fluent_select(class: &mut ClassInfo) {
    for idx in 0..class.methods.len() {
        let declares_class = class.methods[idx]
            .return_type
            .as_ref()
            .is_some_and(|ty| ty.is_named(ZEND_DB_SELECT));
        if declares_class && class.methods[idx].native_return_type.is_none() {
            update_method_at(class, idx, |method| {
                method.return_type = Some(PhpType::parse("static"));
            });
        }
    }
}

/// What the escaper casts to a string: what the development branch's
/// `escapeHtml()` declares, `Phrase` included.
const CASTABLE_TO_STRING: &str = "string|int|float|Stringable";

/// The escaper's methods that cast the one value they escape.
const ESCAPER_CASTS: &[(&str, &str)] = &[
    ("escapeHtmlAttr", "$string"),
    ("escapeUrl", "$string"),
    ("encodeUrlParam", "$string"),
    ("escapeJs", "$string"),
    ("escapeCss", "$string"),
    ("escapeXssInUrl", "$data"),
];

/// `escapeHtml()` and `escapeJsQuote()` return an array of strings for an
/// array and a string otherwise, and the escaper's methods escape anything
/// they can cast to a string.
///
/// A method is left alone when its value is no longer declared as the
/// release does, or when it already declares a conditional return.
fn patch_escaper(class: &mut ClassInfo) {
    let per_value = PhpType::parse("($data is array ? string[] : string)");
    for method in ["escapeHtml", "escapeJsQuote"] {
        let Some(idx) = method_index(class, method) else {
            continue;
        };
        let declared = &class.methods[idx];
        if declared.conditional_return().is_some()
            || declared
                .parameters
                .first()
                .is_none_or(|p| p.name != "$data")
            || !declared
                .return_type
                .as_ref()
                .is_some_and(is_string_or_array)
        {
            continue;
        }
        let html = method == "escapeHtml";
        let per_value = per_value.clone();
        update_method_at(class, idx, |method| {
            method.extras_mut().conditional_return = Some(per_value);
            if html && let Some(data) = method.parameters.make_mut().first_mut() {
                data.type_hint = Some(PhpType::parse(&format!(
                    "{CASTABLE_TO_STRING}|array<{CASTABLE_TO_STRING}>"
                )));
            }
        });
    }
    for (method, param) in ESCAPER_CASTS {
        widen_string_param(class, method, param, CASTABLE_TO_STRING);
    }
}

/// Whether `ty` is the `string|array` a release's escaper declares.
fn is_string_or_array(ty: &PhpType) -> bool {
    let TypeKind::Union(members) = ty.kind() else {
        return false;
    };
    members.len() == 2
        && members.iter().any(|m| m.is_string_type())
        && members.iter().any(PhpType::is_array_like)
}

/// The message manager's methods that add a message from its text.
const MESSAGE_ADDERS: &[&str] = &[
    "addError",
    "addWarning",
    "addNotice",
    "addSuccess",
    "addErrorMessage",
    "addWarningMessage",
    "addNoticeMessage",
    "addSuccessMessage",
];

/// `$param` of `method` takes a `Stringable` (a `Phrase`) as well as the
/// `string` it declares, as the development branch declares it.
fn accept_stringable(class: &mut ClassInfo, method: &str, param: &str) {
    widen_string_param(class, method, param, "string|Stringable");
}

/// Retype `$param` of `method` as `wider` when it is declared `string` (or
/// `string|null`, which stays nullable) in a docblock only.
fn widen_string_param(class: &mut ClassInfo, method: &str, param: &str, wider: &str) {
    let Some(idx) = method_index(class, method) else {
        return;
    };
    let Some(at) = class.methods[idx]
        .parameters
        .iter()
        .position(|p| p.name == param)
    else {
        return;
    };
    let declared = &class.methods[idx].parameters[at];
    if declared.native_type_hint.is_some()
        || !declared.type_hint.as_ref().is_some_and(is_docblock_string)
    {
        return;
    }
    let nullable = declared.type_hint.as_ref().is_some_and(|ty| {
        matches!(ty.kind(), TypeKind::Nullable(_)) || ty.union_members().iter().any(|m| m.is_null())
    });
    let wider = if nullable {
        PhpType::parse(&format!("{wider}|null"))
    } else {
        PhpType::parse(wider)
    };
    update_method_at(class, idx, |method| {
        method.parameters.make_mut()[at].type_hint = Some(wider);
    });
}

const RESOLVER_CONTEXT: &str = "Magento\\Framework\\GraphQl\\Query\\Resolver\\ContextInterface";

/// The context Magento's GraphQL endpoint hands every resolver.
const QUERY_CONTEXT: &str = "Magento\\GraphQl\\Model\\Query\\ContextInterface";

/// A resolver's `$context` is declared as the framework's context, whose
/// `di.xml` preference is a deprecated class, but what Magento passes it is
/// the GraphQL module's context, which declares the extension attributes
/// the modules add (the store, the customer).
fn patch_resolver_context(class: &mut ClassInfo) {
    let Some(idx) = method_index(class, "resolve") else {
        return;
    };
    let Some(at) = class.methods[idx]
        .parameters
        .iter()
        .position(|p| p.name == "$context")
    else {
        return;
    };
    let declared = &class.methods[idx].parameters[at];
    if !declared
        .type_hint
        .as_ref()
        .is_none_or(|ty| ty.is_named(RESOLVER_CONTEXT))
    {
        return;
    }
    update_method_at(class, idx, |method| {
        method.parameters.make_mut()[at].type_hint = Some(PhpType::named(atom(QUERY_CONTEXT)));
    });
}

/// Whether `ty` is `string`, `?string`, or `string|null`.
fn is_docblock_string(ty: &PhpType) -> bool {
    if ty.is_string_type() {
        return true;
    }
    let TypeKind::Union(members) = ty.kind() else {
        return false;
    };
    members.len() == 2
        && members.iter().any(PhpType::is_string_type)
        && members.iter().any(PhpType::is_null)
}

/// Declare `name(params): returns` on an interface that leaves out a member
/// every implementation has.
///
/// Each parameter is its name, type, and default value. The method is
/// virtual, as an `@method` tag declares it, but a class implementing the
/// interface is still reported when it leaves it out, so only a member
/// every implementation really has belongs here. Left alone when the
/// interface already declares it.
fn add_method(class: &mut ClassInfo, name: &str, params: &[(&str, &str, &str)], returns: &str) {
    if class.get_method_ci(name).is_some() {
        return;
    }
    let mut method = MethodInfo::virtual_method(name, Some(returns));
    method.parameters = params
        .iter()
        .map(|(param, ty, default)| ParameterInfo {
            name: atom(param),
            is_required: false,
            type_hint: Some(PhpType::parse(ty)),
            native_type_hint: None,
            description: None,
            default_value: Some((*default).to_string()),
            is_variadic: false,
            is_reference: false,
            closure_this_type: None,
            param_out_type: None,
            callable_invocation: None,
            expected_values: None,
            is_docblock_only: false,
        })
        .collect::<Vec<_>>()
        .into();
    class.methods.make_mut().push(Arc::new(method));
}

/// `ButtonList::update()` sets any property of a button, a release's
/// docblock says only to a `string`.
fn patch_button_update(class: &mut ClassInfo) {
    let Some(idx) = method_index(class, "update") else {
        return;
    };
    let Some(at) = class.methods[idx]
        .parameters
        .iter()
        .position(|p| p.name == "$data")
    else {
        return;
    };
    let declared = &class.methods[idx].parameters[at];
    if declared.native_type_hint.is_some()
        || !declared
            .type_hint
            .as_ref()
            .is_some_and(PhpType::is_string_type)
    {
        return;
    }
    update_method_at(class, idx, |method| {
        method.parameters.make_mut()[at].type_hint = Some(PhpType::mixed());
    });
}

const BLOCK_INTERFACE: &str = "Magento\\Framework\\View\\Element\\BlockInterface";
const ABSTRACT_BLOCK: &str = "Magento\\Framework\\View\\Element\\AbstractBlock";
const ABSTRACT_HELPER: &str = "Magento\\Framework\\App\\Helper\\AbstractHelper";

/// A layout's `createBlock()`, `addBlock()`, and `getBlockSingleton()`
/// return the block class they are named, bounded by `bound`.
///
/// `addBlock()` also takes the block itself, which it returns.
/// `Layout::getBlockSingleton()` declares an `AbstractHelper` in the
/// releases, which is a slip: it returns the block.
fn patch_block_factories(class: &mut ClassInfo, bound: &str) {
    let declared: &[&str] = &[BLOCK_INTERFACE, ABSTRACT_BLOCK];
    make_named_generic(class, "createBlock", "$type", bound, declared);
    make_named_generic(class, "addBlock", "$block", bound, declared);
    make_named_generic(
        class,
        "getBlockSingleton",
        "$type",
        bound,
        &[BLOCK_INTERFACE, ABSTRACT_BLOCK, ABSTRACT_HELPER],
    );
}

/// The template a block or helper factory binds from the name it is given.
const NAMED_TEMPLATE: &str = "T";

/// `$method(Foo::class)` returns a `Foo`, which is a `bound`.
///
/// `$param` takes a `class-string<T>` or any other string (a virtual type,
/// a name built at runtime), which binds nothing and leaves the call
/// returning the `bound`. A parameter the release declares to take an
/// object as well (`addBlock()`'s) takes a `T` as well.
///
/// Left alone when the method no longer takes `$param` first, types it
/// natively, already declares templates, or declares a return type other
/// than one of `declared`.
fn make_named_generic(
    class: &mut ClassInfo,
    method: &str,
    param: &str,
    bound: &str,
    declared: &[&str],
) {
    let Some(idx) = method_index(class, method) else {
        return;
    };
    let method = &class.methods[idx];
    let Some(first) = method.parameters.first() else {
        return;
    };
    let takes_object = first.type_hint.as_ref().is_some_and(|ty| {
        ty.union_members()
            .iter()
            .any(|member| declared.iter().any(|name| member.is_named(name)))
    });
    if first.name != param
        || first.native_type_hint.is_some()
        || !first
            .type_hint
            .as_ref()
            .is_none_or(|ty| ty.is_string_type() || takes_object)
        || !method.template_params().is_empty()
        || !method
            .return_type
            .as_ref()
            .is_some_and(|ty| declared.iter().any(|name| ty.is_named(name)))
    {
        return;
    }
    let param = first.name;
    let template = atom(NAMED_TEMPLATE);
    let mut accepted = vec![
        PhpType::class_string(Some(PhpType::named(template))),
        PhpType::string(),
    ];
    if takes_object {
        accepted.push(PhpType::named(template));
    }
    update_method_at(class, idx, |method| {
        if let Some(first) = method.parameters.make_mut().first_mut() {
            first.type_hint = Some(PhpType::union(accepted));
        }
        method.return_type = Some(PhpType::named(template));
        let extras = method.extras_mut();
        extras.template_params.push(template);
        extras
            .template_param_bounds
            .insert(template, PhpType::named(atom(bound)));
        extras.template_bindings.push((template, param));
    });
}

/// `$method(Foo::class)` returns a `Foo`.
///
/// The parameter takes a `class-string<TObject>` or any other string, so a
/// name that is not a class is still accepted. `declared` is the return
/// type the method must declare to be patched (`None` for `mixed` or
/// none at all). The template is bounded by `object`, which is what each
/// builds, and which keeps the argument checked against the parameter: an
/// unbounded template would leave nothing to check it against.
///
/// Left alone when the method no longer takes `$param` first, types it
/// natively, already declares templates, or declares another return type.
fn make_generic(class: &mut ClassInfo, method: &str, param: &str, declared: Option<&str>) {
    let Some(idx) = method_index(class, method) else {
        return;
    };
    let method = &class.methods[idx];
    let Some(first) = method.parameters.first() else {
        return;
    };
    let returns_declared = match (&method.return_type, declared) {
        (None, _) => true,
        (Some(ty), None) => ty.is_mixed(),
        (Some(ty), Some(name)) => ty.is_named(name),
    };
    if first.name != param
        || first.native_type_hint.is_some()
        || first
            .type_hint
            .as_ref()
            .is_some_and(|ty| !ty.is_string_type())
        || !method.template_params().is_empty()
        || !returns_declared
    {
        return;
    }
    let param = first.name;
    let template = atom(TEMPLATE);
    update_method_at(class, idx, |method| {
        if let Some(first) = method.parameters.make_mut().first_mut() {
            first.type_hint = Some(PhpType::union(vec![
                PhpType::class_string(Some(PhpType::named(template))),
                PhpType::string(),
            ]));
        }
        method.return_type = Some(PhpType::named(template));
        let extras = method.extras_mut();
        extras.template_params.push(template);
        extras
            .template_param_bounds
            .insert(template, PhpType::named(atom("object")));
        extras.template_bindings.push((template, param));
    });
}

/// `getCollectionMock()` mocks a `Data\Collection`, so its class name
/// must name one.
///
/// Left alone when the method no longer takes `$className` first as a
/// plain `string`.
fn patch_collection_mock(class: &mut ClassInfo) {
    let Some(idx) = method_index(class, "getCollectionMock") else {
        return;
    };
    let Some(first) = class.methods[idx].parameters.first() else {
        return;
    };
    if first.name != "$className"
        || first.native_type_hint.is_some()
        || !first.type_hint.as_ref().is_none_or(PhpType::is_string_type)
    {
        return;
    }
    update_method_at(class, idx, |method| {
        if let Some(first) = method.parameters.make_mut().first_mut() {
            first.type_hint = Some(PhpType::class_string(Some(PhpType::named(atom(
                DATA_COLLECTION,
            )))));
        }
    });
}

/// `create(ResultFactory::TYPE_JSON)` returns a `Json`, and
/// `create(ResultFactory::TYPE_PAGE)` the page the factory's `TPage`
/// stands for.
///
/// Left alone when the class already declares templates, or the method no
/// longer takes `$type` first, already declares a conditional return, or
/// declares a return type other than `ResultInterface`.
fn patch_result_factory(class: &mut ClassInfo) {
    if !class.template_params.is_empty() {
        return;
    }
    let Some(idx) = method_index(class, "create") else {
        return;
    };
    let method = &class.methods[idx];
    if method.parameters.first().is_none_or(|p| p.name != "$type")
        || method.conditional_return().is_some()
        || !method
            .return_type
            .as_ref()
            .is_some_and(|ty| ty.is_named(RESULT_INTERFACE))
    {
        return;
    }
    // A value that is none of the constants (one `di.xml` maps, or one
    // only known at runtime) keeps the interface rather than a union of
    // every result class.
    let conditional = RESULT_TYPES.iter().rev().fold(
        PhpType::named(atom(RESULT_INTERFACE)),
        |else_type, (value, class)| {
            let then_type = RESULT_TEMPLATES
                .iter()
                .find(|(mapped, _)| mapped == value)
                .map_or(*class, |(_, template)| template);
            PhpType::conditional_answering_undecided(
                "$type",
                false,
                PhpType::literal_string_value(value),
                PhpType::named(atom(then_type)),
                else_type,
                UndecidedReading::ElseBranch,
            )
        },
    );
    update_method_at(class, idx, |method| {
        method.extras_mut().conditional_return = Some(conditional);
    });
    for (value, template) in RESULT_TEMPLATES {
        let Some((_, framework)) = RESULT_TYPES.iter().find(|(mapped, _)| mapped == value) else {
            continue;
        };
        let template = atom(template);
        class.template_params.push(template);
        class
            .template_param_bounds
            .insert(template, PhpType::named(atom(framework)));
        class
            .template_param_defaults
            .insert(template, PhpType::named(atom(framework)));
    }
}

/// The action's two result factories become templates, which an admin
/// action binds to what the admin area hands it.
///
/// Left alone when the class already declares templates, or either
/// property is no longer declared as the factory it is corrected for.
fn patch_framework_action(class: &mut ClassInfo) {
    if !class.template_params.is_empty() {
        return;
    }
    let mut found = [None; 2];
    for (at, property) in class.properties.iter().enumerate() {
        for (slot, (name, declared, _)) in ACTION_FACTORIES.iter().enumerate() {
            if property.name.as_str() == *name
                && property
                    .type_hint
                    .as_ref()
                    .is_some_and(|ty| ty.is_named(declared))
            {
                found[slot] = Some(at);
            }
        }
    }
    let [Some(results), Some(redirects)] = found else {
        return;
    };
    for (at, (_, declared, template)) in [results, redirects].into_iter().zip(ACTION_FACTORIES) {
        let mut property = (*class.properties[at]).clone();
        property.type_hint = Some(PhpType::named(atom(template)));
        class.properties.make_mut()[at] = Arc::new(property);
        add_action_template(class, template, declared);
    }
}

/// `Action` passes its parent's templates on, so that a subclass of it can
/// bind them.
///
/// Left alone when the class already declares templates or generic
/// arguments for its parent.
fn patch_framework_action_subclass(class: &mut ClassInfo) {
    if !class.template_params.is_empty()
        || !class.extends_generics.is_empty()
        || class
            .parent_class
            .is_none_or(|parent| parent != FRAMEWORK_ABSTRACT_ACTION)
    {
        return;
    }
    for (_, declared, template) in ACTION_FACTORIES {
        add_action_template(class, template, declared);
    }
    class.extends_generics.push((
        atom(FRAMEWORK_ABSTRACT_ACTION),
        ACTION_FACTORIES
            .iter()
            .map(|(_, _, template)| PhpType::named(atom(template)))
            .collect(),
    ));
}

/// An admin action's `$resultFactory` builds the backend's results, and its
/// `$resultRedirectFactory` is the backend's.
///
/// Left alone when the class already declares generic arguments for its
/// parent, or extends neither of the framework's actions.
fn patch_backend_action(class: &mut ClassInfo) {
    let Some(parent) = class.parent_class else {
        return;
    };
    if !class.extends_generics.is_empty()
        || !matches!(
            parent.as_str(),
            FRAMEWORK_ABSTRACT_ACTION | FRAMEWORK_ACTION
        )
    {
        return;
    }
    let results = PhpType::generic(
        RESULT_FACTORY,
        BACKEND_RESULTS
            .iter()
            .map(|class| PhpType::named(atom(class)))
            .collect(),
    );
    let redirects = PhpType::named(atom(BACKEND_REDIRECT_FACTORY));
    class
        .extends_generics
        .push((parent, vec![results, redirects]));
}

/// Add `template`, bounded by and defaulting to the class `declared`.
fn add_action_template(class: &mut ClassInfo, template: &str, declared: &str) {
    let template = atom(template);
    class.template_params.push(template);
    class
        .template_param_bounds
        .insert(template, PhpType::named(atom(declared)));
    class
        .template_param_defaults
        .insert(template, PhpType::named(atom(declared)));
}
