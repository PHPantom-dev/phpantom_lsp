use super::*;

// ─── Property / constant access ─────────────────────────────────────────────

pub(super) fn extract_access_expr<'a>(
    access: &'a Access<'a>,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    match access {
        Access::Property(pa) => {
            extract_from_expression(pa.object, ctx, scope_start);
            extract_property_access(pa.object, &pa.property, false, ctx, scope_start)
        }
        Access::NullSafeProperty(pa) => {
            extract_from_expression(pa.object, ctx, scope_start);
            extract_property_access(pa.object, &pa.property, true, ctx, scope_start)
        }
        Access::StaticProperty(spa) => {
            let subject_text = subject_text_of(spa.class, ctx.content);
            emit_class_expr_span(spa.class, ClassRefContext::Other, ctx, scope_start);

            if let Variable::Direct(dv) = &spa.property {
                let prop_name = {
                    let s = bytes_to_str(dv.name);
                    crate::atom::atom(s.strip_prefix('$').unwrap_or(s))
                };
                ctx.spans.push(SymbolSpan {
                    start: dv.span.start.offset,
                    end: dv.span.end.offset,
                    kind: SymbolKind::MemberAccess {
                        subject_text,
                        member_name: prop_name,
                        is_static: true,
                        is_method_call: false,
                        docblock_ref: DocblockMemberRef::No,
                        is_array_callable: false,
                        is_nullsafe: false,
                        usage: PropertyUse::Read,
                    },
                });
            } else {
                // The variable in `Foo::$$name` holds the property's name.
                extract_variable_symbol_spans(&spa.property, ctx, scope_start);
            }
        }
        Access::ClassConstant(cca) => {
            let subject_text = subject_text_of(cca.class, ctx.content);
            emit_class_expr_span(cca.class, ClassRefContext::Other, ctx, scope_start);

            // In `Foo::class` the navigable part is `Foo`.
            if let ClassLikeConstantSelector::Identifier(ident) = &cca.constant
                && !crate::parser::is_class_fetch(cca)
            {
                ctx.spans.push(SymbolSpan {
                    start: ident.span.start.offset,
                    end: ident.span.end.offset,
                    kind: SymbolKind::MemberAccess {
                        subject_text,
                        member_name: crate::atom::atom(bytes_to_str(ident.value)),
                        is_static: true,
                        is_method_call: false,
                        docblock_ref: DocblockMemberRef::No,
                        is_array_callable: false,
                        is_nullsafe: false,
                        usage: PropertyUse::Read,
                    },
                });
            } else if let ClassLikeConstantSelector::Expression(selector) = &cca.constant {
                extract_from_expression(selector.expression, ctx, scope_start);
            }
        }
    }
}

/// What a property link reads beyond its receiver, which the caller has
/// visited already.
pub(super) fn extract_property_access_members<'a>(
    access: &'a Access<'a>,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    match access {
        Access::Property(pa) => {
            extract_property_access(pa.object, &pa.property, false, ctx, scope_start)
        }
        Access::NullSafeProperty(pa) => {
            extract_property_access(pa.object, &pa.property, true, ctx, scope_start)
        }
        _ => extract_access_expr(access, ctx, scope_start),
    }
}

/// `$object->property` or `$object?->property`, after its receiver.
fn extract_property_access<'a>(
    object: &'a Expression<'a>,
    property: &'a ClassLikeMemberSelector<'a>,
    is_nullsafe: bool,
    ctx: &mut ExtractionCtx<'a>,
    scope_start: u32,
) {
    let subject_text = ctx.spine_texts.subject_text_of(object, ctx.content);
    match property {
        ClassLikeMemberSelector::Identifier(ident) => {
            ctx.spans.push(SymbolSpan {
                start: ident.span.start.offset,
                end: ident.span.end.offset,
                kind: SymbolKind::MemberAccess {
                    subject_text,
                    member_name: crate::atom::atom_bytes(ident.value),
                    is_static: false,
                    is_method_call: false,
                    docblock_ref: DocblockMemberRef::No,
                    is_array_callable: false,
                    is_nullsafe,
                    usage: PropertyUse::Read,
                },
            });
        }
        _ => extract_dynamic_selector(property, ctx, scope_start),
    }
}
