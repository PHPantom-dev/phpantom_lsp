//! The signature Mockery's mock factories share.
//!
//! `Mockery::mock()`, `spy()` and `namedMock()`, `Mockery\Container::mock()`
//! and the global `mock()` / `spy()` / `namedMock()` helpers take
//! `...$args` and return a mock of whatever classes those arguments name.
//! Mockery 1.5 to 1.6.12 said so with a `@template TMock` bound from
//! `class-string<TMock>`, which misses every spelling but a lone class name
//! (`Foo::class . '[doFoo]'`, `'alias:' . Foo::class`, a second interface,
//! the mock name `namedMock()` takes first), and 1.6.13 dropped it,
//! returning a bare `MockInterface`.
//!
//! Every version is given the same signature: each argument is a string,
//! an object or an array, and the result is `MockInterface&TMock` with a
//! `TMock` nothing binds from a parameter. The call site binds it from the arguments instead
//! (see [`crate::type_engine::call_resolution::mockery`]).

use crate::atom::{Atom, AtomMap, atom};
use crate::php_type::PhpType;
use crate::types::{FunctionInfo, MethodInfo, ParameterInfo};

/// The template a mock factory's return type names for the mocked classes.
pub(crate) const MOCK_TEMPLATE: &str = "TMock";

/// The interface every Mockery mock implements.
const MOCK_INTERFACE: &str = "Mockery\\MockInterface";

/// Whether `method` of the class `fqn` is one of Mockery's mock factories.
pub(crate) fn is_mock_factory_method(fqn: &str, method: &str) -> bool {
    match fqn {
        "Mockery" => is_mock_helper(method),
        "Mockery\\Container" => method.eq_ignore_ascii_case("mock"),
        _ => false,
    }
}

/// Whether a global function named `name` may be one of Mockery's helpers.
pub(crate) fn is_mock_helper(name: &str) -> bool {
    ["mock", "spy", "namedMock"]
        .iter()
        .any(|helper| helper.eq_ignore_ascii_case(name))
}

/// Whether the factory named `name` takes the mock's own name first.
pub(crate) fn names_the_mock(name: &str) -> bool {
    name.eq_ignore_ascii_case("namedMock")
}

/// Whether a factory with these templates has been given the shared
/// signature, so that the call site decides what `TMock` is.
pub(crate) fn is_patched(templates: &[Atom], bindings: &[(Atom, Atom)]) -> bool {
    bindings.is_empty() && matches!(templates, [t] if t.as_str() == MOCK_TEMPLATE)
}

/// Whether `parameters` are Mockery's lone `...$args`.
fn takes_mock_args(parameters: &[ParameterInfo]) -> bool {
    matches!(
        parameters,
        [p] if p.is_variadic && p.name == "$args" && p.native_type_hint.is_none()
    )
}

/// Whether `return_type` is a Mockery mock, as every version declares it.
fn returns_mock(return_type: Option<&PhpType>) -> bool {
    return_type.is_some_and(|ty| {
        ty.intersection_members()
            .iter()
            .any(|member| member.is_named(MOCK_INTERFACE))
    })
}

/// Give a factory method of `fqn` the shared signature.
pub(super) fn patch_method(fqn: &str, method: &mut MethodInfo) -> bool {
    if !is_mock_factory_method(fqn, &method.name)
        || !takes_mock_args(&method.parameters)
        || !returns_mock(method.return_type.as_ref())
    {
        return false;
    }
    let (args, return_type) = shared_signature(&method.parameters);
    method.parameters = args.into();
    method.return_type = Some(return_type);
    let extras = method.extras_mut();
    extras.template_params = vec![atom(MOCK_TEMPLATE)];
    extras.template_param_bounds = AtomMap::default();
    extras.template_param_defaults = Box::default();
    extras.template_bindings = Vec::new();
    true
}

/// Give a global helper the shared signature.
pub(super) fn patch_function(func: &mut FunctionInfo) {
    if func.namespace.is_some()
        || !is_mock_helper(&func.name)
        || !takes_mock_args(&func.parameters)
        || !returns_mock(func.return_type.as_ref())
    {
        return;
    }
    let (args, return_type) = shared_signature(&func.parameters);
    func.parameters = args.into();
    func.return_type = Some(return_type);
    func.template_params = vec![atom(MOCK_TEMPLATE)];
    func.template_param_bounds = AtomMap::default();
    func.template_param_defaults = Box::default();
    func.template_bindings = Vec::new();
}

/// `...$args` and `MockInterface&TMock`.
///
/// Each argument is a string, an object or an array, the only kinds the
/// factories' argument parser does not throw for: a class name or mock
/// spec, an object to proxy or a closure, and the constructor arguments or
/// a map of expectations.
fn shared_signature(parameters: &[ParameterInfo]) -> (Vec<ParameterInfo>, PhpType) {
    let mut args = parameters[0].clone();
    args.type_hint = Some(PhpType::generic(
        "array",
        vec![PhpType::union(vec![
            PhpType::string(),
            PhpType::object(),
            PhpType::array(),
        ])],
    ));
    let return_type = PhpType::intersection(vec![
        PhpType::named(atom(MOCK_INTERFACE)),
        PhpType::named(atom(MOCK_TEMPLATE)),
    ]);
    (vec![args], return_type)
}
