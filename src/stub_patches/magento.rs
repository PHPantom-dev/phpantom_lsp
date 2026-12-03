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
//! Each correction is keyed on the exact FQN, and leaves alone a
//! declaration that no longer looks the way it is corrected for.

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
        "Magento\\Framework\\Controller\\ResultFactory" => patch_result_factory(class),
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

/// `create(ResultFactory::TYPE_JSON)` returns a `Json`.
///
/// Left alone when the method no longer takes `$type` first, already
/// declares a conditional return, or declares a return type other than
/// `ResultInterface`.
fn patch_result_factory(class: &mut ClassInfo) {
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
            PhpType::conditional_answering_undecided(
                "$type",
                false,
                PhpType::literal_string_value(value),
                PhpType::named(atom(class)),
                else_type,
                UndecidedReading::ElseBranch,
            )
        },
    );
    update_method_at(class, idx, |method| {
        method.extras_mut().conditional_return = Some(conditional);
    });
}
