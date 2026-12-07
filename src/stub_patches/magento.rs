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
//! Each correction is keyed on the exact FQN, and leaves alone a
//! declaration that no longer looks the way it is corrected for.

use std::sync::Arc;

use crate::atom::atom;
use crate::php_type::{PhpType, UndecidedReading};
use crate::types::ClassInfo;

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
        "Magento\\Backend\\App\\AbstractAction" => patch_backend_action(class),
        _ => return false,
    }
    true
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
