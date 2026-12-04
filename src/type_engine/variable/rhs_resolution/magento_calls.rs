//! Magento calls in an assignment whose return type a Magento declaration
//! decides.

use std::sync::Arc;

use mago_syntax::cst::*;

use crate::magento::templates::{BLOCK_VARIABLE, BlockDataRead};
use crate::type_engine::resolver::VarResolutionCtx;
use crate::types::{ClassInfo, ResolvedType};

/// What a read of `$block`'s data in a template returns: the type the
/// layouts give the argument it reads (see
/// [`crate::Backend::magento_block_data_type`]).
pub(super) fn try_resolve_block_data_type(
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
        let (key, _, _) = crate::virtual_members::laravel::helpers::resolved_string_literal(
            argument.value(),
            ctx.file.content,
        )?;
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
pub(super) fn try_resolve_block_lookup_type(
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
    let (key, _, _) = crate::virtual_members::laravel::helpers::resolved_string_literal(
        argument.value(),
        ctx.file.content,
    )?;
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
