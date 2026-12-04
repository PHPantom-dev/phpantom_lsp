//! The template names a Magento block names for itself (see
//! [`crate::magento::template_names`]): the argument of a
//! `setTemplate()` call and the default of a `$_template` property.
//!
//! A name written without its module is the module's of the class it is
//! written in when the block is `$this`, as `AbstractBlock` reads it from
//! the block's class.  On any other block the class is not known here, so
//! only a name with its module is read there.
//!
//! Also the configuration path a class constant holds (see
//! [`crate::magento::config_paths`]), when the constant is named the way
//! Magento names those.

use super::*;
use crate::magento::layout::block_module;
use crate::magento::template_names::template_key;
use crate::symbol_map::StringKeyKind;
use crate::virtual_members::laravel::helpers::resolved_string_literal;

/// The module a template written without its module in the class being
/// extracted belongs to.
fn own_module(ctx: &ExtractionCtx<'_>) -> Option<String> {
    enclosing_class(ctx).and_then(block_module)
}

fn push_template_span(value: &Expression<'_>, module: Option<&str>, ctx: &mut ExtractionCtx<'_>) {
    let Some((name, start, end)) = resolved_string_literal(value, ctx.content) else {
        return;
    };
    let Some(key) = template_key(name, module) else {
        return;
    };
    ctx.spans.push(SymbolSpan {
        start: start as u32,
        end: end as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::MagentoTemplate,
            key,
            is_write: false,
            is_optional: false,
        },
    });
}

/// Record the template a `setTemplate()` call names.
pub(in crate::symbol_map::extraction) fn record_magento_template_call(
    object: &Expression<'_>,
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.magento || !member_name.eq_ignore_ascii_case("setTemplate") {
        return;
    }
    let Some(value) = argument_expr_for_parameter(argument_list, "template") else {
        return;
    };
    let module = if is_this(object) {
        own_module(ctx)
    } else {
        None
    };
    push_template_span(value, module.as_deref(), ctx);
}

/// Record the template the default of a `$_template` property names.
pub(in crate::symbol_map::extraction) fn record_magento_template_property(
    property: &Property<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.magento {
        return;
    }
    let Property::Plain(plain) = property else {
        return;
    };
    for item in plain.items.iter() {
        let PropertyItem::Concrete(concrete) = item else {
            continue;
        };
        if concrete.variable.name != b"$_template" {
            continue;
        }
        let module = own_module(ctx);
        push_template_span(concrete.value, module.as_deref(), ctx);
    }
}

/// Record the configuration path a class constant named the way Magento
/// names the ones that hold one (`XML_PATH_…`) holds.
pub(in crate::symbol_map::extraction) fn record_magento_config_path_constant(
    constant: &ClassLikeConstant<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.magento {
        return;
    }
    for item in constant.items.iter() {
        let name = crate::atom::literal_bytes_to_str(item.name.value).unwrap_or("");
        if !crate::magento::config_paths::is_config_path_constant(name) {
            continue;
        }
        let Some((value, start, end)) = resolved_string_literal(item.value, ctx.content) else {
            continue;
        };
        if !crate::magento::config_paths::looks_like_config_path(value) {
            continue;
        }
        ctx.spans.push(SymbolSpan {
            start: start as u32,
            end: end as u32,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::MagentoConfigPath,
                key: value.to_string(),
                is_write: false,
                is_optional: false,
            },
        });
    }
}
