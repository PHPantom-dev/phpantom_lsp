use mago_syntax::cst::*;

use crate::atom::bytes_to_str;
use crate::parser::{resolved_string_literal, string_literal_at_range};
use crate::symbol_map::extraction::ExtractionCtx;
use crate::symbol_map::extraction::is_identifier;
use crate::symbol_map::extraction::string_spans::{
    push_string_key_span, try_emit_string_key_span_partial_for_parameter,
};
use crate::symbol_map::{
    DocblockMemberRef, StringKeyKind, SubjectText, SymbolKind, SymbolSpan, TypedReceiverSite,
};

/// Emit the spans an `#[Autowire]` attribute names: `service:` a service
/// ID, `param:` a parameter, and its value an `@id` service reference or
/// the `%name%` placeholders it is built from.
pub(super) fn emit_autowire_attribute_spans(
    argument_list: &PartialArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.symfony {
        return;
    }
    for (index, argument) in argument_list.arguments.iter().enumerate() {
        let (parameter, value) = match argument {
            PartialArgument::Named(named) => (bytes_to_str(named.name.value), named.value),
            PartialArgument::Positional(positional) if index == 0 => ("value", positional.value),
            _ => continue,
        };
        match parameter {
            "service" => push_string_key_span(
                StringKeyKind::ServiceId,
                false,
                false,
                value,
                ctx.content,
                &mut ctx.spans,
            ),
            "param" => push_string_key_span(
                StringKeyKind::ContainerParameter,
                false,
                false,
                value,
                ctx.content,
                &mut ctx.spans,
            ),
            "env" => {
                if let Some((raw, _, end)) = string_literal_at_range(value, ctx.content)
                    && let Some(name) = crate::symfony::resources::env_name(raw)
                {
                    ctx.spans.push(crate::symfony::resources::key_span(
                        StringKeyKind::Env,
                        name,
                        end as usize - name.len(),
                        false,
                    ));
                }
            }
            "value" => emit_autowire_value_spans(value, ctx.content, &mut ctx.spans),
            _ => {}
        }
    }
}

/// Emit the serializer groups an attribute's arguments name (see
/// [`crate::symfony::serializer`]).
pub(super) fn emit_serializer_group_spans(
    attribute: crate::symfony::serializer::GroupsAttribute,
    argument_list: &PartialArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let (groups, is_write) = crate::symfony::serializer::attribute_groups(attribute, argument_list);
    for group in groups {
        push_string_key_span(
            StringKeyKind::SerializerGroup,
            is_write,
            false,
            group,
            ctx.content,
            &mut ctx.spans,
        );
    }
}

/// Record the serializer groups the context of a serializer call names, for
/// the type engine to confirm against its receiver.
pub(super) fn record_serializer_context_sites(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let Some((receiver, groups)) =
        crate::symfony::serializer::call_context_groups(member_name, argument_list)
    else {
        return;
    };
    for group in groups {
        if let Some((key, start, end)) = resolved_string_literal(group, ctx.content) {
            ctx.typed_receiver_sites.push(TypedReceiverSite {
                start: start as u32,
                end: end as u32,
                key: key.to_string(),
                is_write: false,
                is_optional: false,
                guards: 0,
                receiver,
            });
        }
    }
}

/// Emit the template a `#[Template]` attribute renders the action's result
/// with.
pub(super) fn emit_template_attribute_span(
    argument_list: &PartialArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.symfony {
        return;
    }
    try_emit_string_key_span_partial_for_parameter(
        StringKeyKind::TwigTemplate,
        argument_list,
        "template",
        ctx.content,
        &mut ctx.spans,
    );
}

/// Emit the fields a form type maps to its data class, as accesses to the
/// data class's properties (see [`crate::symfony::forms`]).
pub(super) fn emit_symfony_form_field_spans(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.symfony {
        return;
    }
    let resolve = |written: &str, offset: u32| {
        ctx.resolved_name_at(offset)
            .map_or_else(|| written.to_string(), str::to_string)
    };
    let Some(form) = crate::symfony::forms::form_fields(class, &resolve) else {
        return;
    };
    let (written, offset) = form.data_class;
    // Rooted, so the class is not read again against this file's
    // namespace and imports.
    let data_class = format!("\\{}", resolve(written, offset).trim_start_matches('\\'));
    for (start, end) in form.fields {
        let field = &ctx.content[start as usize..end as usize];
        if !is_identifier(field) {
            continue;
        }
        ctx.spans.push(SymbolSpan {
            start,
            end,
            kind: SymbolKind::MemberAccess {
                subject_text: SubjectText::owned(data_class.clone()),
                member_name: crate::atom::atom(field),
                is_static: false,
                is_method_call: false,
                docblock_ref: DocblockMemberRef::PropertyPath,
                is_array_callable: false,
                is_nullsafe: false,
                usage: crate::symbol_map::PropertyUse::Read,
            },
        });
    }
}

/// Emit the configuration keys a bundle's `getConfigTreeBuilder()`
/// declares (see [`crate::symfony::config_tree`]).
pub(super) fn emit_symfony_config_tree_spans(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.symfony {
        return;
    }
    let resolve = |written: &str, offset: u32| {
        ctx.resolved_name_at(offset)
            .map_or_else(|| written.to_string(), str::to_string)
    };
    let keys = crate::symfony::config_tree::tree_builder_keys(class, &resolve);
    ctx.spans
        .extend(keys.into_iter().map(|(key, start, end)| SymbolSpan {
            start,
            end,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::SymfonyConfigKey,
                key,
                is_write: true,
                is_optional: false,
            },
        }));
}

/// The names an `#[Autowire]` value is written in terms of: `'@app.mailer'`
/// injects a service (`'@@'` escapes a literal `@`), and any other string
/// is resolved for `%name%` parameter placeholders.
fn emit_autowire_value_spans(value: &Expression<'_>, content: &str, spans: &mut Vec<SymbolSpan>) {
    // The raw source: a name has no escapes in it, so its offsets are the
    // same in the source as in the value.
    let Some((raw, start, _)) = string_literal_at_range(value, content) else {
        return;
    };
    if let Some(id) = raw.strip_prefix('@') {
        if !id.is_empty() && !id.starts_with(['@', '=']) && !id.contains('\\') {
            spans.push(crate::symfony::resources::key_span(
                StringKeyKind::ServiceId,
                id,
                start as usize + 1,
                false,
            ));
        }
        return;
    }
    crate::symfony::resources::scan_parameter_placeholders(raw, start as usize, spans);
}
