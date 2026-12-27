//! What invoking an array callable or a callable string calls and returns.
//!
//! `[$object, 'method']`, `[Foo::class, 'method']` and `['Foo', 'method']`
//! name the method they call exactly, so invoking one is the same call as
//! `$object->method()` or `Foo::method()`.

use std::sync::Arc;

use super::{CallScope, OutParamCallee, typed_magic_call_handler};
use crate::php_type::{PhpType, ShapeEntry, TypeKind};
use crate::type_engine::resolver::{FileCtx, FunctionLoaderFn};
use crate::types::{ClassInfo, MethodInfo};
use crate::virtual_members::ResolvedClassCache;

/// The return type of the method the array callable `callable` names, with
/// `self` and `static` bound to the class it is called on.
///
/// `None` when `callable` is not a two-element array naming a method by a
/// literal string, or the method cannot be found.  A class named in the
/// first slot (`Foo::class`, `'Foo'`) is called statically, so only its static
/// methods answer: PHP refuses to call an instance method that way.
pub(crate) fn array_callable_return_type(
    callable: &PhpType,
    file: &FileCtx<'_>,
    current_class_fqn: &str,
    resolved_class_cache: Option<&ResolvedClassCache>,
) -> Option<PhpType> {
    let current_class = crate::type_engine::variable::closure_resolution::find_owner_by_name(
        current_class_fqn,
        file.all_classes,
        file.class_loader,
    );
    with_array_callable_method(
        callable,
        file,
        current_class_fqn,
        resolved_class_cache,
        |owner, method| {
            let receiver = &callable.shape_entries()?.first()?.value_type;
            let run = typed_magic_call_handler(
                method,
                owner,
                &method.name,
                !receiver.is_object_like(),
                CallScope {
                    current_class: current_class.as_deref(),
                    receiver_binds_scope: receiver.holds_late_bound(),
                },
                file.class_loader,
            )
            .unwrap_or(method);
            Some(
                run.return_type
                    .as_ref()?
                    .replace_self_bound(&owner.fqn(), None),
            )
        },
    )
}

/// The return type of what the callable string `callable` names: the
/// function `'strlen'`, or the static method `'Foo::bar'`, with `self` and
/// `static` bound to the class it is called on.
pub(crate) fn string_callable_return_type(
    callable: &PhpType,
    file: &FileCtx<'_>,
    current_class: Option<&ClassInfo>,
    function_loader: FunctionLoaderFn<'_>,
    resolved_class_cache: Option<&ResolvedClassCache>,
) -> Option<PhpType> {
    match string_callee(callable, file, function_loader, resolved_class_cache)? {
        OutParamCallee::Function(function) => function.return_type,
        OutParamCallee::Method(class, name) => {
            let method = class.get_method(&name)?;
            let scope = CallScope {
                current_class,
                receiver_binds_scope: false,
            };
            let run =
                typed_magic_call_handler(method, &class, &name, true, scope, file.class_loader)
                    .unwrap_or(method);
            Some(
                run.return_type
                    .as_ref()?
                    .replace_self_bound(&class.fqn(), None),
            )
        }
    }
}

/// The function or static method the callable string `callable` names.
///
/// PHP reads a callable string as a fully qualified name, whatever
/// namespace the string is written in.
fn string_callee(
    callable: &PhpType,
    file: &FileCtx<'_>,
    function_loader: FunctionLoaderFn<'_>,
    resolved_class_cache: Option<&ResolvedClassCache>,
) -> Option<OutParamCallee> {
    let TypeKind::Literal(literal) = callable.kind() else {
        return None;
    };
    let text = literal.string_content()?;
    let is_name = |name: &str| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '\\' || !c.is_ascii())
    };
    let text = text.trim_start_matches('\\');
    if let Some((class, method_name)) = text.split_once("::") {
        if !is_name(class) || !is_name(method_name) {
            return None;
        }
        let owner = (file.class_loader)(crate::class_lookup::Fqn::new(class))?;
        let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
            &owner,
            file.class_loader,
            resolved_class_cache,
        );
        // Named by its class, the method is called statically, which PHP
        // refuses for an instance method.
        let name = merged.get_method(method_name).filter(|m| m.is_static)?.name;
        return Some(OutParamCallee::Method(merged, name));
    }
    if !is_name(text) {
        return None;
    }
    let function = function_loader?(&format!("\\{text}"), 0)?;
    Some(OutParamCallee::Function(Box::new(function)))
}

/// The functions and methods that calling a value of one of `types` runs,
/// one for each callable string or array callable among the alternatives.
///
/// The flag says whether every alternative but `null` named one.
pub(crate) fn named_callees<'t>(
    types: impl IntoIterator<Item = &'t PhpType>,
    file: &FileCtx<'_>,
    current_class_fqn: &str,
    function_loader: FunctionLoaderFn<'_>,
    resolved_class_cache: Option<&ResolvedClassCache>,
) -> (Vec<OutParamCallee>, bool) {
    let mut callees = Vec::new();
    let mut all_named = true;
    for ty in types {
        for member in ty.union_members() {
            if member.is_null() {
                continue;
            }
            let callee = string_callee(member, file, function_loader, resolved_class_cache)
                .or_else(|| {
                    with_array_callable_method(
                        member,
                        file,
                        current_class_fqn,
                        resolved_class_cache,
                        |class, method| {
                            Some(OutParamCallee::Method(Arc::clone(class), method.name))
                        },
                    )
                });
            match callee {
                Some(callee) => callees.push(callee),
                None => all_named = false,
            }
        }
    }
    (callees, all_named)
}

/// Read a resolved array callable's method through the shared type engine.
pub(crate) fn with_array_callable_method<T>(
    callable: &PhpType,
    file: &FileCtx<'_>,
    current_class_fqn: &str,
    resolved_class_cache: Option<&ResolvedClassCache>,
    mut visit: impl FnMut(&Arc<ClassInfo>, &MethodInfo) -> Option<T>,
) -> Option<T> {
    let [receiver, method] = callable.shape_entries()? else {
        return None;
    };
    let positional = |entry: &ShapeEntry, index: &str| {
        !entry.optional && entry.key.as_deref().is_none_or(|k| k == index)
    };
    if !positional(receiver, "0") || !positional(method, "1") {
        return None;
    }
    let TypeKind::Literal(literal) = method.value_type.kind() else {
        return None;
    };
    let method_name = literal.string_content()?;
    let receiver = &receiver.value_type;
    with_callable_method(
        receiver,
        &method_name,
        file,
        current_class_fqn,
        resolved_class_cache,
        &mut visit,
    )
}

/// Read the method a typed callable receiver names, preserving its generics.
pub(crate) fn with_callable_method<T>(
    receiver: &PhpType,
    method_name: &str,
    file: &FileCtx<'_>,
    current_class_fqn: &str,
    resolved_class_cache: Option<&ResolvedClassCache>,
    visit: &mut dyn FnMut(&Arc<ClassInfo>, &MethodInfo) -> Option<T>,
) -> Option<T> {
    match receiver.kind() {
        TypeKind::Nullable(inner) => {
            return with_callable_method(
                inner,
                method_name,
                file,
                current_class_fqn,
                resolved_class_cache,
                visit,
            );
        }
        TypeKind::Union(members) | TypeKind::Intersection(members) => {
            return members.iter().find_map(|member| {
                with_callable_method(
                    member,
                    method_name,
                    file,
                    current_class_fqn,
                    resolved_class_cache,
                    visit,
                )
            });
        }
        _ => {}
    }
    let static_only = !receiver.is_object_like();
    let owners = if static_only {
        crate::type_engine::variable::class_string_resolution::classes_named_by_type(
            receiver,
            current_class_fqn,
            file.all_classes,
            file.class_loader,
        )
    } else {
        crate::type_engine::type_resolution::type_hint_to_classes_typed(
            receiver,
            current_class_fqn,
            file.all_classes,
            file.class_loader,
        )
    };

    let hinted = match receiver.kind() {
        TypeKind::ClassString(Some(inner)) => inner,
        _ => receiver,
    };
    // A receiver without type arguments (`$this`, a bare class name) keeps
    // the class's own template parameters, as a direct method call does.
    let args = match hinted.kind() {
        TypeKind::Generic(generic) => generic.args.as_slice(),
        _ => &[],
    };
    let current_class = crate::type_engine::variable::closure_resolution::find_owner_by_name(
        current_class_fqn,
        file.all_classes,
        file.class_loader,
    );
    owners.iter().find_map(|owner| {
        // A callable the enclosing class builds from its own private method
        // of a subclass.  `static` still names the subclass.
        if let Some(private) = crate::inheritance::private_member_owner(
            owner,
            crate::inheritance::AccessedMember::method(method_name, static_only),
            current_class.as_deref(),
            file.class_loader,
            resolved_class_cache,
        ) {
            let declaring = private.class_info?;
            let mut method = declaring.get_method(method_name)?.clone();
            if static_only && !method.is_static {
                return None;
            }
            method.return_type = method.return_type.map(|ty| {
                ty.replace_bare_self_with(&private.type_string)
                    .replace_self_bound(&owner.fqn(), None)
            });
            return visit(&declaring, &method);
        }
        // The class cache reloads the raw declaration, so retain the type's
        // arguments when merging inherited methods into a callable receiver.
        let merged = crate::virtual_members::resolve_class_fully_with_type_args(
            owner,
            file.class_loader,
            resolved_class_cache,
            args,
        );
        let method = merged.get_method(method_name)?;
        if static_only && !method.is_static {
            return None;
        }
        visit(&merged, method)
    })
}
