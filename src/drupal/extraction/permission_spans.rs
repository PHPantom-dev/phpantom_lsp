//! The Drupal permissions a route, requirement or access check names.

use super::route_spans::array_entry;
use crate::call_args::argument_at;
use crate::parser::resolved_string_literal;
use crate::symbol_map::StringKeyKind;
use crate::symbol_map::extraction::prelude::*;
use crate::symbol_map::extraction::string_spans::push_string_key_span;

/// Record the permissions `new Route()` requires: the `_permission` of its
/// requirements array, the third argument.
pub(crate) fn emit_drupal_route_permission_spans(
    class: &Expression<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal {
        return;
    }
    let Expression::Identifier(identifier) = class else {
        return;
    };
    let resolved = ctx
        .resolved_name_at(identifier.span().start.offset)
        .unwrap_or_else(|| bytes_to_str(identifier.value()));
    if resolved
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(SYMFONY_ROUTE)
        && let Some(requirements) = argument_at(argument_list, 2, b"requirements")
    {
        push_requirements_permissions(requirements, ctx.content, &mut ctx.spans);
    }
}

const SYMFONY_ROUTE: &str = "Symfony\\Component\\Routing\\Route";

/// Record the permissions a method call reads: the `_permission` a route's
/// `setRequirement()` or `setRequirements()` sets.  The calls that check a
/// permission on an account or a role are recorded with the receiver they
/// need (see `receiver_method`).
pub(crate) fn emit_drupal_requirement_permission_spans(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let is = |name: &str| member_name.eq_ignore_ascii_case(name);
    if !ctx.drupal || !(is("setRequirement") || is("setRequirements")) {
        return;
    }
    if is("setRequirement") {
        let is_permission = argument_at(argument_list, 0, b"key")
            .and_then(|key| resolved_string_literal(key, ctx.content))
            .is_some_and(|(key, _, _)| key == "_permission");
        if is_permission && let Some(value) = argument_at(argument_list, 1, b"regex") {
            push_requirement_permissions(value, ctx.content, &mut ctx.spans);
        }
    } else if let Some(requirements) = argument_at(argument_list, 0, b"requirements") {
        push_requirements_permissions(requirements, ctx.content, &mut ctx.spans);
    }
}

/// Record the permissions a static call reads: the second argument of
/// `AccessResult::allowedIfHasPermission()`, and each one in the array
/// `allowedIfHasPermissions()` takes second.
pub(crate) fn emit_drupal_static_permission_spans(
    class: &str,
    method: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal {
        return;
    }
    let Some(list) = crate::drupal::permissions::static_permission_call(class, method) else {
        return;
    };
    let Some(argument) = argument_at(argument_list, 1, b"permission")
        .or_else(|| argument_at(argument_list, 1, b"permissions"))
    else {
        return;
    };
    if list {
        push_permission_list(argument, ctx.content, &mut ctx.spans);
    } else {
        push_string_key_span(
            StringKeyKind::DrupalPermission,
            false,
            false,
            argument,
            ctx.content,
            &mut ctx.spans,
        );
    }
}

/// Record the permissions `user_role_grant_permissions()` and
/// `user_role_revoke_permissions()`, written as `written`, take in the
/// array they take second.
pub(crate) fn emit_drupal_function_permission_spans(
    written: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal || !crate::drupal::permissions::is_role_permissions_function(written) {
        return;
    }
    if let Some(permissions) = argument_at(argument_list, 1, b"permissions") {
        push_permission_list(permissions, ctx.content, &mut ctx.spans);
    }
}

/// Push a span for each permission an array literal lists.
fn push_permission_list(list: &Expression<'_>, content: &str, spans: &mut Vec<SymbolSpan>) {
    let Some(elements) = crate::parser::array_literal_elements(list) else {
        return;
    };
    for element in elements.iter() {
        if let ArrayElement::Value(value) = element {
            push_string_key_span(
                StringKeyKind::DrupalPermission,
                false,
                false,
                value.value,
                content,
                spans,
            );
        }
    }
}

/// Push the spans of the permissions a requirements array's `_permission`
/// names.
pub(super) fn push_requirements_permissions(
    requirements: &Expression<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    if let Some(value) = array_entry(requirements, "_permission", content) {
        push_requirement_permissions(value, content, spans);
    }
}

/// Push the spans of the permissions a `_permission` requirement written
/// as `value` names, each part of an `a+b` or `a,b` on its own.
fn push_requirement_permissions(
    value: &Expression<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    // A string with escapes reads differently from its text, whose
    // offsets the parts would not match.
    if let Some((text, start, end)) = resolved_string_literal(value, content)
        && text.len() == end - start
    {
        spans.extend(crate::drupal::permissions::requirement_spans(text, start));
    }
}
