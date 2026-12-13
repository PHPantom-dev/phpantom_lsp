//! Config-resource names (`Storage::disk('s3')`, `#[Cache('redis')]`) written
//! where an argument picked by parameter name sits.

use super::*;

/// Emit a config-backed resource name from a parameter selected by name or
/// positional slot.
pub(crate) fn try_emit_laravel_config_resource_span_for_parameter(
    resource: crate::symbol_map::LaravelConfigResource,
    shape: crate::laravel::symbol_map::resources::ResourceArgumentShape,
    access: crate::laravel::symbol_map::resources::ResourceAccess,
    argument_list: &ArgumentList<'_>,
    parameter: &str,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    let Some(argument) = argument_expr_for_parameter(argument_list, parameter) else {
        return;
    };
    let elements = match argument {
        Expression::Array(array) if shape.accepts_array() => Some(&array.elements),
        Expression::LegacyArray(array) if shape.accepts_array() => Some(&array.elements),
        _ => None,
    };
    if let Some(elements) = elements {
        for element in elements.iter() {
            let value = match element {
                ArrayElement::KeyValue(element) => element.value,
                ArrayElement::Value(element) => element.value,
                ArrayElement::Variadic(_) | ArrayElement::Missing(_) => continue,
            };
            push_string_key_span(
                crate::symbol_map::StringKeyKind::ConfigResource(resource),
                access.is_write(),
                access.is_optional(),
                value,
                content,
                spans,
            );
        }
    } else if shape.accepts_scalar() {
        push_string_key_span(
            crate::symbol_map::StringKeyKind::ConfigResource(resource),
            access.is_write(),
            access.is_optional(),
            argument,
            content,
            spans,
        );
    }
}

/// Attribute counterpart of named parameter selection for config resources.
pub(crate) fn try_emit_laravel_config_resource_span_partial_for_parameter(
    resource: crate::symbol_map::LaravelConfigResource,
    access: crate::laravel::symbol_map::resources::ResourceAccess,
    argument_list: &PartialArgumentList<'_>,
    parameter: &str,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    let Some(expr) = partial_argument_expr_for_parameter(argument_list, parameter) else {
        return;
    };
    push_string_key_span(
        crate::symbol_map::StringKeyKind::ConfigResource(resource),
        access.is_write(),
        access.is_optional(),
        expr,
        content,
        spans,
    );
}
