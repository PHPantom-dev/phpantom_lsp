//! Magento calls in an assignment whose return type a Magento declaration
//! decides.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use mago_syntax::cst::*;

use crate::atom::Atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::magento::templates::{BLOCK_VARIABLE, BlockDataRead};
use crate::php_type::PhpType;
use crate::type_engine::resolver::{ResolutionCtx, VarResolutionCtx};
use crate::type_engine::subject_expr::SubjectExpr;
use crate::types::{ClassInfo, ResolvedType};
use crate::virtual_members::ResolvedClassCache;

/// What a read of `$block`'s data in a template returns: the type the
/// layouts give the argument it reads (see
/// [`crate::Backend::magento_block_data_type`]).
pub(crate) fn try_resolve_block_data_type(
    object: &Expression<'_>,
    method_name: &str,
    argument_list: Option<&ArgumentList<'_>>,
    owners: &[Arc<ClassInfo>],
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let Expression::Variable(Variable::Direct(variable)) = object else {
        return None;
    };
    if variable.name != BLOCK_VARIABLE.as_bytes() {
        return None;
    }
    let backend = ctx.file.backend?;
    let uri = ctx.file.uri?;
    let argument_list = argument_list?;
    let read = if method_name.eq_ignore_ascii_case("getData") {
        if argument_list.arguments.len() != 1 {
            return None;
        }
        let argument = crate::call_args::first_param_arg(argument_list, "key")?;
        let (key, _, _) =
            crate::parser::resolved_string_literal(argument.value(), ctx.file.content)?;
        BlockDataRead::GetData(key)
    } else if argument_list.arguments.is_empty() {
        BlockDataRead::Getter(method_name)
    } else {
        return None;
    };
    let ty = backend.magento_block_data_type(uri, read, |method| {
        owners.iter().any(|owner| {
            crate::virtual_members::resolve_class_fully_maybe_cached(
                owner,
                ctx.file.class_loader,
                ctx.resolved_class_cache,
            )
            .get_method_ci(method)
            .is_some()
        })
    })?;
    Some(
        crate::type_engine::type_ops::resolution::resolved_types_for_hint(
            ty,
            "",
            ctx.file.all_classes,
            ctx.file.class_loader,
        ),
    )
}

/// What `getBlock('name')` on a Magento layout or `getChildBlock('alias')`
/// on a block returns: the classes the layouts give the block (see
/// [`crate::Backend::magento_block_call_type`]).
pub(crate) fn try_resolve_block_lookup_type(
    method_name: &str,
    argument_list: Option<&ArgumentList<'_>>,
    owners: &[Arc<ClassInfo>],
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    if !method_name.eq_ignore_ascii_case("getBlock")
        && !method_name.eq_ignore_ascii_case("getChildBlock")
    {
        return None;
    }
    let backend = ctx.file.backend?;
    let argument_list = argument_list?;
    if argument_list.arguments.len() != 1 {
        return None;
    }
    let argument = argument_list.arguments.first()?;
    let (key, _, _) = crate::parser::resolved_string_literal(argument.value(), ctx.file.content)?;
    let ty = backend.magento_block_call_type(
        method_name,
        key,
        owners.iter().map(Arc::as_ref),
        ctx.file.class_loader,
    )?;
    Some(
        crate::type_engine::type_ops::resolution::resolved_types_for_hint(
            ty,
            "",
            ctx.file.all_classes,
            ctx.file.class_loader,
        ),
    )
}

/// What `_getExtensionAttributes()` returns on an extensible model or data
/// object, in an assignment (see [`extension_attributes_type`]).
pub(crate) fn try_resolve_extension_attributes_type(
    method_name: &str,
    owners: &[Arc<ClassInfo>],
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let ty = extension_attributes_type(
        method_name,
        owners.iter().map(Arc::as_ref),
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    )?;
    Some(
        crate::type_engine::type_ops::resolution::resolved_types_for_hint(
            ty,
            "",
            ctx.file.all_classes,
            ctx.file.class_loader,
        ),
    )
}

/// What `_getExtensionAttributes()` returns on an extensible model or data
/// object, in a chain (see [`extension_attributes_type`]).
pub(crate) fn extension_attributes_call_type(
    method_name: &str,
    receiver: &[ResolvedType],
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    extension_attributes_type(
        method_name,
        receiver
            .iter()
            .filter_map(|resolved| resolved.class_info.as_deref()),
        ctx.file.class_loader,
        ctx.resolved_class_cache,
    )
}

const EXTENSIBLE_DATA_INTERFACE: &str = "Magento\\Framework\\Api\\ExtensibleDataInterface";
const EXTENSION_ATTRIBUTES_INTERFACE: &str =
    "Magento\\Framework\\Api\\ExtensionAttributesInterface";

/// The extension interface `_getExtensionAttributes()` returns on the first
/// of `owners` that has one.
///
/// `AbstractExtensibleModel` and `AbstractExtensibleObject` declare an
/// `ExtensionAttributesInterface`, but Magento's extension attributes
/// factory creates the object from the data interface the class
/// implements: the first that extends `ExtensibleDataInterface` and
/// declares its own `getExtensionAttributes()`, which Magento requires to
/// return its `FooExtensionInterface`. That return type, less the `null`
/// the getter allows for, is the call's.
///
/// `None` for any other method, and for a class that overrides the method
/// with a type of its own or implements no such interface.
fn extension_attributes_type<'a>(
    method_name: &str,
    owners: impl Iterator<Item = &'a ClassInfo>,
    class_loader: &ResolvedClassLoader<'_>,
    cache: Option<&ResolvedClassCache>,
) -> Option<PhpType> {
    if !method_name.eq_ignore_ascii_case("_getExtensionAttributes") {
        return None;
    }
    owners.into_iter().find_map(|owner| {
        let resolved =
            crate::virtual_members::resolve_class_fully_maybe_cached(owner, class_loader, cache);
        let declared = resolved.get_method_ci(method_name)?;
        if declared.is_static
            || !declared
                .return_type
                .as_ref()
                .is_some_and(|ty| ty.is_named(EXTENSION_ATTRIBUTES_INTERFACE))
        {
            return None;
        }
        extension_interface_of(owner, class_loader)
    })
}

/// The return type of `getExtensionAttributes()`, less `null`, on the data
/// interface of `class` Magento's extension attributes factory picks.
fn extension_interface_of(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    // The class's own interfaces before its parent's, each before the
    // interfaces it extends.
    let mut queue: VecDeque<Atom> = class.interfaces.iter().copied().collect();
    let mut parents: HashSet<Atom> = HashSet::new();
    let mut parent = class.parent_class;
    while let Some(name) = parent {
        if !parents.insert(name) {
            break;
        }
        let Some(loaded) = class_loader(Fqn::new(name.as_str())) else {
            break;
        };
        queue.extend(loaded.interfaces.iter().copied());
        parent = loaded.parent_class;
    }
    let mut seen: HashSet<Atom> = HashSet::new();
    while let Some(name) = queue.pop_front() {
        if !seen.insert(name) || name == EXTENSIBLE_DATA_INTERFACE {
            continue;
        }
        let Some(interface) = class_loader(Fqn::new(name.as_str())) else {
            continue;
        };
        if let Some(getter) = interface
            .methods
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("getExtensionAttributes"))
            && crate::class_lookup::is_subtype_of(
                &interface,
                EXTENSIBLE_DATA_INTERFACE,
                class_loader,
            )
        {
            let ty = getter.return_type.as_ref()?;
            let ty = ty.non_null_type().unwrap_or_else(|| ty.clone());
            return (!ty.is_named(EXTENSION_ATTRIBUTES_INTERFACE)).then_some(ty);
        }
        queue.extend(interface.interfaces.iter().copied());
    }
    None
}

/// What a read of `$block`'s data in a Magento template returns (see
/// [`Backend::magento_block_data_type`]).
pub(crate) fn block_data_type(
    base: &SubjectExpr,
    method_name: &str,
    text_args: &str,
    receiver: &[ResolvedType],
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    if !matches!(base, SubjectExpr::Variable(name) if name == BLOCK_VARIABLE) {
        return None;
    }
    let backend = ctx.file.backend?;
    let uri = ctx.file.uri?;
    let read = if method_name.eq_ignore_ascii_case("getData") {
        if crate::text_scan::split_top_level_commas(text_args).len() != 1 {
            return None;
        }
        BlockDataRead::GetData(crate::type_engine::call_resolution::first_literal_text_arg(
            text_args, "key",
        )?)
    } else if text_args.trim().is_empty() {
        BlockDataRead::Getter(method_name)
    } else {
        return None;
    };
    backend.magento_block_data_type(uri, read, |method| {
        receiver
            .iter()
            .filter_map(|resolved| resolved.class_info.as_deref())
            .any(|owner| {
                crate::virtual_members::resolve_class_fully_maybe_cached(
                    owner,
                    ctx.file.class_loader,
                    ctx.resolved_class_cache,
                )
                .get_method_ci(method)
                .is_some()
            })
    })
}

/// What `getBlock('name')` on a Magento layout or `getChildBlock('alias')`
/// on a block returns (see [`Backend::magento_block_call_type`]).
pub(crate) fn block_lookup_type(
    method_name: &str,
    text_args: &str,
    receiver: &[ResolvedType],
    ctx: &ResolutionCtx<'_>,
) -> Option<PhpType> {
    if !method_name.eq_ignore_ascii_case("getBlock")
        && !method_name.eq_ignore_ascii_case("getChildBlock")
    {
        return None;
    }
    let backend = ctx.file.backend?;
    let args = crate::text_scan::split_top_level_commas(text_args);
    let [only] = args.as_slice() else {
        return None;
    };
    let key = crate::text_scan::unquote_php_string(only.trim())?;
    backend.magento_block_call_type(
        method_name,
        key,
        receiver
            .iter()
            .filter_map(|resolved| resolved.class_info.as_deref()),
        ctx.file.class_loader,
    )
}
