//! The template names a Magento block names for itself (see
//! [`crate::magento::template_names`]): the argument of a
//! `setTemplate()` call and the default of a `$_template` property.
//!
//! A name written without its module is the module's of the class it is
//! written in when the block is `$this`, as `AbstractBlock` reads it from
//! the block's class.  On any other block the class is not known here, so
//! only a name with its module is read there.
//!
//! Also the module a `registration.php` registers (see
//! [`crate::magento::module_names`]), and the configuration path a class
//! constant holds (see
//! [`crate::magento::config_paths`]), when the constant is named the way
//! Magento names those, and the ACL resource of an `ADMIN_RESOURCE`
//! constant (see [`crate::magento::acl`]).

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
    // The module part gets a span of its own only where the literal is
    // written as it reads.
    let raw = ctx
        .content
        .get(start..end)
        .filter(|raw| *raw == name)
        .unwrap_or_default();
    if raw.is_empty() {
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
    } else {
        crate::magento::template_names::push_template_spans(key, raw, start, &mut ctx.spans);
    }
}

/// Record the module name a `registration.php` registers a module as: the
/// second argument of `ComponentRegistrar::register()` when the first is
/// `ComponentRegistrar::MODULE`.
pub(in crate::symbol_map::extraction) fn record_magento_module_registration(
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let mut arguments = argument_list.arguments.iter();
    let (Some(kind), Some(name)) = (arguments.next(), arguments.next()) else {
        return;
    };
    let kind_span = kind.value().span();
    let written = ctx
        .content
        .get(kind_span.start.offset as usize..kind_span.end.offset as usize)
        .unwrap_or_default();
    let is_module = written.ends_with("::MODULE")
        || resolved_string_literal(kind.value(), ctx.content)
            .is_some_and(|(value, _, _)| value == "module");
    if !is_module {
        return;
    }
    let Some((value, start, end)) = resolved_string_literal(name.value(), ctx.content) else {
        return;
    };
    if !crate::magento::module_names::is_module_name(value) {
        return;
    }
    ctx.spans.push(SymbolSpan {
        start: start as u32,
        end: end as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::MagentoModule,
            key: value.to_string(),
            is_write: true,
            is_optional: false,
        },
    });
}

/// Record the module names the `modules` entry of `app/etc/config.php`
/// lists: an array of module names, each switched on or off by an integer.
pub(in crate::symbol_map::extraction) fn emit_magento_enabled_modules(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.magento {
        return;
    }
    for element in elements.iter() {
        let ArrayElement::KeyValue(entry) = element else {
            continue;
        };
        if !resolved_string_literal(entry.key, ctx.content)
            .is_some_and(|(key, _, _)| key == "modules")
        {
            continue;
        }
        let modules = match entry.value {
            Expression::Array(array) => &array.elements,
            Expression::LegacyArray(array) => &array.elements,
            _ => continue,
        };
        let mut found = Vec::new();
        for module in modules.iter() {
            let ArrayElement::KeyValue(module) = module else {
                return;
            };
            let Some((name, start, end)) = resolved_string_literal(module.key, ctx.content) else {
                return;
            };
            if !matches!(
                module.value,
                Expression::Literal(literal::Literal::Integer(_))
            ) || !crate::magento::module_names::is_module_name(name)
            {
                return;
            }
            found.push((name, start, end));
        }
        for (name, start, end) in found {
            ctx.spans.push(SymbolSpan {
                start: start as u32,
                end: end as u32,
                kind: SymbolKind::StringKey {
                    kind: StringKeyKind::MagentoModule,
                    key: name.to_string(),
                    is_write: false,
                    is_optional: true,
                },
            });
        }
    }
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
/// names the ones that hold one (`XML_PATH_…`) holds, and the ACL resource
/// an `ADMIN_RESOURCE` constant holds.
pub(in crate::symbol_map::extraction) fn record_magento_string_constant(
    constant: &ClassLikeConstant<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.magento {
        return;
    }
    for item in constant.items.iter() {
        let name = crate::atom::literal_bytes_to_str(item.name.value).unwrap_or("");
        if name == crate::magento::acl::ADMIN_RESOURCE_CONSTANT {
            if let Some((value, start, end)) = resolved_string_literal(item.value, ctx.content)
                && crate::magento::acl::is_resource_id(value)
                && ctx.content.get(start..end) == Some(value)
            {
                crate::magento::acl::push_resource_spans(value, start, false, &mut ctx.spans);
            }
            continue;
        }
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
