//! Connection names whose config subtree is determined by the receiver's type.

use super::*;

/// The receiver and parameter that identify a connection or queue selection.
pub(crate) fn laravel_selection_method(method: &str) -> Option<(ReceiverClass, &'static str)> {
    if method.eq_ignore_ascii_case("connection") {
        Some((ReceiverClass::LaravelConnection, "name"))
    } else if method.eq_ignore_ascii_case("onConnection") {
        Some((ReceiverClass::LaravelQueueConnection, "connection"))
    } else if method.eq_ignore_ascii_case("onQueue") {
        Some((ReceiverClass::LaravelQueueName, "queue"))
    } else {
        None
    }
}

/// Record a connection property default without assuming what its class is.
pub(in crate::symbol_map::extraction) fn record_connection_property(
    property: &Property<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if property.modifiers().iter().any(Modifier::is_static) {
        return;
    }
    let items = match property {
        Property::Plain(plain) => plain.items.as_slice(),
        Property::Hooked(hooked) => std::slice::from_ref(&hooked.item),
    };
    for item in items {
        if let PropertyItem::Concrete(item) = item
            && item.variable.name == b"$connection"
        {
            record_typed_string_site(ReceiverClass::LaravelConnectionProperty, item.value, ctx);
        }
    }
}

/// The object whose connection a plain property assignment selects.
pub(crate) fn connection_assignment_receiver<'ast, 'arena>(
    assign: &'ast Assignment<'arena>,
) -> Option<&'ast Expression<'arena>> {
    if !assign.operator.is_assign() {
        return None;
    }
    let Expression::Access(Access::Property(access)) = assign.lhs else {
        return None;
    };
    let ClassLikeMemberSelector::Identifier(property) = &access.property else {
        return None;
    };
    (property.value == b"connection").then_some(access.object)
}
