//! What the code does with each property it accesses.
//!
//! The walk meets a write target as an ordinary expression, long after the
//! assignment, `unset()`, or `foreach` around it has been left behind, so
//! those constructs note the properties they touch here, by the offset of
//! the property's name, and the finished spans are tagged in one pass.

use mago_syntax::cst::ForeachTarget;

use super::*;

/// Note the property a write to `expr` targets, if any.
///
/// A dynamic selector (`$obj->$name`) has no span to tag, and null-safe
/// access is never a valid write target.
///
/// The walk descends through the shapes that put a property somewhere other
/// than the top of the expression: array offsets (`$obj->items[0][1] = …`,
/// which reach the property indirectly), destructuring patterns
/// (`[$obj->a, [$obj->b]] = …`), and references.
pub(super) fn note_write_target(
    expr: &Expression<'_>,
    usage: PropertyUse,
    uses: &mut Vec<(u32, PropertyUse)>,
) {
    match expr {
        Expression::Access(Access::Property(access)) => {
            if let ClassLikeMemberSelector::Identifier(ident) = &access.property {
                uses.push((ident.span.start.offset, usage));
            }
            note_offset_fetches(access.object, uses);
        }
        Expression::Access(Access::StaticProperty(access)) => {
            if let Variable::Direct(variable) = &access.property {
                uses.push((variable.span.start.offset, usage));
            }
        }
        Expression::ArrayAccess(access) => {
            note_write_target(access.array, through_offset(usage), uses)
        }
        Expression::ArrayAppend(append) => {
            note_write_target(append.array, through_offset(usage), uses)
        }
        Expression::Array(array) => note_destructured(&array.elements, uses),
        Expression::LegacyArray(array) => note_destructured(&array.elements, uses),
        Expression::List(list) => note_destructured(&list.elements, uses),
        Expression::Parenthesized(inner) => note_write_target(inner.expression, usage, uses),
        Expression::UnaryPrefix(unary) if unary.operator.is_reference() => {
            note_write_target(unary.operand, PropertyUse::Reference, uses)
        }
        _ => {}
    }
}

/// How a write to one of its offsets uses an array.
fn through_offset(usage: PropertyUse) -> PropertyUse {
    match usage {
        PropertyUse::OffsetFetch => PropertyUse::OffsetFetch,
        _ => PropertyUse::Offset,
    }
}

/// Note the arrays a write to a property of `object` fetches for writing.
///
/// PHP fetches everything left of the written property for writing too.  An
/// object met on the way (`$obj->owner->name = …`) is only read, but an
/// array the object was taken out of (`$obj->items[0]->name = …`) counts as
/// modified, whatever happens to its element.
fn note_offset_fetches(object: &Expression<'_>, uses: &mut Vec<(u32, PropertyUse)>) {
    let mut object = object;
    loop {
        match object {
            Expression::Access(Access::Property(access)) => object = access.object,
            Expression::Parenthesized(inner) => object = inner.expression,
            Expression::ArrayAccess(_) => {
                return note_write_target(object, PropertyUse::OffsetFetch, uses);
            }
            _ => return,
        }
    }
}

/// Note the write targets of a destructuring pattern's elements.
///
/// Only the values are targets: a key (`['k' => $obj->prop]`) is read.
fn note_destructured(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    uses: &mut Vec<(u32, PropertyUse)>,
) {
    for element in elements.iter() {
        let value = match element {
            ArrayElement::KeyValue(entry) => entry.value,
            ArrayElement::Value(entry) => entry.value,
            ArrayElement::Variadic(entry) => entry.value,
            ArrayElement::Missing(_) => continue,
        };
        note_write_target(value, PropertyUse::Write, uses);
    }
}

/// Note the properties a `foreach` header writes: its key and value
/// targets, and the array it walks when the value is taken by reference.
pub(super) fn note_foreach_uses(foreach: &Foreach<'_>, uses: &mut Vec<(u32, PropertyUse)>) {
    let value = match &foreach.target {
        ForeachTarget::Value(target) => target.value,
        ForeachTarget::KeyValue(target) => {
            note_write_target(target.key, PropertyUse::Write, uses);
            target.value
        }
    };
    note_write_target(value, PropertyUse::Write, uses);
    if matches!(value, Expression::UnaryPrefix(unary) if unary.operator.is_reference()) {
        note_write_target(foreach.expression, PropertyUse::OffsetFetch, uses);
    }
}

/// Note the properties `expr` reads as the operand of `isset()`, `empty()`,
/// or `??`, which silence the whole chain up to the nearest call.
pub(super) fn note_isset_operand(expr: &Expression<'_>, uses: &mut Vec<(u32, PropertyUse)>) {
    let mut operand = expr;
    loop {
        let (object, property) = match operand {
            Expression::Access(Access::Property(access)) => (access.object, &access.property),
            Expression::Access(Access::NullSafeProperty(access)) => {
                (access.object, &access.property)
            }
            Expression::Access(Access::StaticProperty(access)) => {
                if let Variable::Direct(variable) = &access.property {
                    uses.push((variable.span.start.offset, PropertyUse::Isset));
                }
                return;
            }
            Expression::ArrayAccess(access) => {
                operand = access.array;
                continue;
            }
            Expression::Parenthesized(inner) => {
                operand = inner.expression;
                continue;
            }
            _ => return,
        };
        if let ClassLikeMemberSelector::Identifier(ident) = property {
            uses.push((ident.span.start.offset, PropertyUse::Isset));
        }
        operand = object;
    }
}

/// Tag the property spans, sorted by start, with the uses noted for them.
pub(super) fn apply_property_uses(spans: &mut [SymbolSpan], uses: &[(u32, PropertyUse)]) {
    for &(offset, noted) in uses {
        let first = spans.partition_point(|span| span.start < offset);
        for span in spans[first..]
            .iter_mut()
            .take_while(|span| span.start == offset)
        {
            if let SymbolKind::MemberAccess {
                usage,
                is_method_call: false,
                ..
            } = &mut span.kind
            {
                *usage = (*usage).max(noted);
            }
        }
    }
}
