//! The Drupal config names and keys a form or call reads and writes.

use crate::call_args::argument_at;
use crate::parser::resolved_string_literal;
use crate::symbol_map::extraction::prelude::*;
use crate::symbol_map::extraction::string_spans::push_string_key_span;
use crate::symbol_map::{ReceiverClass, StringKeyKind, TypedReceiverSite};
use mago_syntax::cst::sequence::TokenSeparatedSequence;

/// Record the configuration name `new ConfigTarget()` reads first, and the
/// keys of that object its property path, a key or a list of them, names
/// second.
pub(crate) fn emit_drupal_config_target_spans(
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
    if !crate::drupal::is_config_target_class(resolved) {
        return;
    }
    let Some(name) = argument_at(argument_list, 0, b"configName") else {
        return;
    };
    push_string_key_span(
        StringKeyKind::DrupalConfigName,
        false,
        false,
        name,
        ctx.content,
        &mut ctx.spans,
    );
    let Some((name, _, _)) = resolved_string_literal(name, ctx.content) else {
        return;
    };
    let Some(path) = argument_at(argument_list, 1, b"propertyPath") else {
        return;
    };
    let keys: Vec<&Expression<'_>> = match crate::parser::array_literal_elements(path) {
        Some(elements) => elements
            .iter()
            .filter_map(|element| match element {
                ArrayElement::Value(value) => Some(value.value),
                _ => None,
            })
            .collect(),
        None => vec![path],
    };
    for key in keys {
        if let Some((key, start, end)) =
            resolved_string_literal(key, ctx.content).filter(|(key, _, _)| !key.is_empty())
        {
            push_config_key_span(name, key, start, end, &mut ctx.spans);
        }
    }
}

/// Push the span of the key `key` of the configuration object `name`,
/// written from `start` to `end`.
fn push_config_key_span(
    name: &str,
    key: &str,
    start: usize,
    end: usize,
    spans: &mut Vec<SymbolSpan>,
) {
    spans.push(SymbolSpan {
        start: start as u32,
        end: end as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::DrupalConfigKey,
            key: crate::drupal::config_keys::config_key(name, key),
            is_write: false,
            is_optional: false,
        },
    });
}

/// Record the field name a call of a fieldable entity's method that takes
/// one names (see [`crate::drupal::fields::field_name_call`]), for the type
/// engine to confirm against its receiver.  A `get()` and a `set()` are a
/// container lookup's and a configurator's too, which their own sites
/// read.
pub(crate) fn record_drupal_field_name_sites(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal {
        return;
    }
    let Some(parameter) = crate::drupal::fields::field_name_call(member_name) else {
        return;
    };
    let Some(name) = argument_at(argument_list, 0, parameter.as_bytes()) else {
        return;
    };
    // A field's name never has a dot, which the service IDs and
    // configuration names other receivers' `get()` takes mostly have.
    let Some((name, start, end)) = resolved_string_literal(name, ctx.content)
        .filter(|(name, _, _)| !name.is_empty() && !name.contains('.'))
    else {
        return;
    };
    ctx.typed_receiver_sites.push(TypedReceiverSite {
        start: start as u32,
        end: end as u32,
        key: name.to_string(),
        is_write: false,
        // `hasField()` asks whether the entity has it.
        is_optional: member_name.eq_ignore_ascii_case("hasField"),
        guards: 0,
        receiver: ReceiverClass::FieldableEntity,
    });
}

/// Record the key an editable config object's `set()` or `clear()` reads,
/// for the type engine to confirm against its receiver, whose type carries
/// the object's name.  Its `get()` is recorded as a container lookup's,
/// which the config object is one of the targets of.
pub(crate) fn record_drupal_config_key_sites(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal {
        return;
    }
    if !member_name.eq_ignore_ascii_case("set") && !member_name.eq_ignore_ascii_case("clear") {
        return;
    }
    let Some(Argument::Positional(key)) = argument_list.arguments.first() else {
        return;
    };
    if let Some((key, start, end)) =
        resolved_string_literal(key.value, ctx.content).filter(|(key, _, _)| !key.is_empty())
    {
        ctx.typed_receiver_sites.push(TypedReceiverSite {
            start: start as u32,
            end: end as u32,
            key: key.to_string(),
            is_write: false,
            is_optional: false,
            guards: 0,
            receiver: ReceiverClass::EditableConfigKeys,
        });
    }
}

/// Record the configuration name a form element's `#config_target` names
/// before its `:`, among the entries of an array literal.
pub(crate) fn emit_drupal_config_target_entry_spans(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal {
        return;
    }
    for element in elements.iter() {
        let ArrayElement::KeyValue(entry) = element else {
            continue;
        };
        let is_target = resolved_string_literal(entry.key, ctx.content)
            .is_some_and(|(key, _, _)| key == "#config_target");
        if !is_target {
            continue;
        }
        if let Some((target, start, end)) = resolved_string_literal(entry.value, ctx.content)
            && target.len() == end - start
        {
            let (name, key) = target.split_once(':').unwrap_or((target, ""));
            if !name.is_empty() && !key.is_empty() {
                let key_start = start + name.len() + 1;
                push_config_key_span(name, key, key_start, end, &mut ctx.spans);
            }
            if !name.is_empty() {
                ctx.spans.push(SymbolSpan {
                    start: start as u32,
                    end: (start + name.len()) as u32,
                    kind: SymbolKind::StringKey {
                        kind: StringKeyKind::DrupalConfigName,
                        key: name.to_string(),
                        is_write: false,
                        is_optional: false,
                    },
                });
            }
        }
    }
}

/// Record each configuration name the array a config factory's
/// `loadMultiple()` takes lists, for the type engine to confirm against
/// its receiver.
pub(crate) fn record_drupal_config_list_sites(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal || !member_name.eq_ignore_ascii_case("loadMultiple") {
        return;
    }
    let Some(Argument::Positional(names)) = argument_list.arguments.first() else {
        return;
    };
    let Some(elements) = crate::parser::array_literal_elements(names.value) else {
        return;
    };
    for element in elements.iter() {
        let ArrayElement::Value(value) = element else {
            continue;
        };
        if let Some((name, start, end)) = resolved_string_literal(value.value, ctx.content)
            .filter(|(name, _, _)| !name.is_empty())
        {
            ctx.typed_receiver_sites.push(TypedReceiverSite {
                start: start as u32,
                end: end as u32,
                key: name.to_string(),
                is_write: false,
                is_optional: false,
                guards: 0,
                receiver: ReceiverClass::ConfigFactory,
            });
        }
    }
}

/// Record the configuration names a config form's
/// `getEditableConfigNames()` returns in an array literal.
pub(crate) fn emit_drupal_editable_config_spans(
    members: &Sequence<'_, ClassLikeMember<'_>>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal {
        return;
    }
    for member in members.iter() {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        if !method
            .name
            .value
            .eq_ignore_ascii_case(b"getEditableConfigNames")
        {
            continue;
        }
        let mut returned = Vec::new();
        mago_syntax::walker::Walker::walk_method(&ReturnWalker, method, &mut returned);
        for value in returned {
            let Some(elements) = crate::parser::array_literal_elements(value) else {
                continue;
            };
            for element in elements.iter() {
                if let ArrayElement::Value(name) = element {
                    push_string_key_span(
                        StringKeyKind::DrupalConfigName,
                        false,
                        false,
                        name.value,
                        ctx.content,
                        &mut ctx.spans,
                    );
                }
            }
        }
    }
}

/// The values a method's `return` statements return.
struct ReturnWalker;

impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, Vec<&'ast Expression<'arena>>>
    for ReturnWalker
{
    crate::ast_walk::iterative_binary_walk!(Vec<&'ast Expression<'arena>>);

    fn walk_in_return(
        &self,
        statement: &'ast Return<'arena>,
        returned: &mut Vec<&'ast Expression<'arena>>,
    ) {
        if let Some(value) = statement.value {
            returned.push(value);
        }
    }
}
