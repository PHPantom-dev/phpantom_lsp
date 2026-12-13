use mago_syntax::cst::*;

use crate::atom::bytes_to_str;
use crate::parser::{resolved_string_literal, string_literal_at_range};
use crate::symbol_map::extraction::ExtractionCtx;
use crate::symbol_map::{ReceiverClass, StringKeyKind, SymbolKind, SymbolSpan, TypedReceiverSite};
use crate::symfony::translations::{DEFAULT_DOMAIN, is_domain_name, translation_key};

/// How a call that translates a message names its domain.
enum DomainArgument<'e, 'a> {
    /// Not at all, or with a literal `null`: the default domain applies.
    Default,
    /// With a string literal.
    Literal(&'e Expression<'a>),
    /// With something else, so which domain the message is in is unknown.
    Unknown,
}

/// The arguments of a call that translates a message: the message, under
/// the parameter name `message_parameter` when it is passed by name, and
/// the domain.
fn translation_arguments<'e, 'a>(
    argument_list: &'e ArgumentList<'a>,
    message_parameter: &str,
) -> (Option<&'e Expression<'a>>, DomainArgument<'e, 'a>) {
    let mut message = None;
    let mut domain = DomainArgument::Default;
    for (index, argument) in argument_list.arguments.iter().enumerate() {
        let (parameter, value) = match argument {
            Argument::Named(named) => (bytes_to_str(named.name.value), named.value),
            Argument::Positional(positional) => match index {
                0 => (message_parameter, positional.value),
                2 => ("domain", positional.value),
                _ => continue,
            },
        };
        if parameter == message_parameter {
            message = Some(value);
        } else if parameter == "domain" {
            domain = match value {
                Expression::Literal(Literal::Null(_)) => DomainArgument::Default,
                Expression::Literal(Literal::String(_)) => DomainArgument::Literal(value),
                _ => DomainArgument::Unknown,
            };
        }
    }
    (message, domain)
}

/// The domain a call translates in, and the range of the literal naming
/// it, or `None` when that cannot be told.
fn translation_domain<'c>(
    domain: DomainArgument<'_, '_>,
    content: &'c str,
) -> Option<(&'c str, Option<(usize, usize)>)> {
    match domain {
        DomainArgument::Default => Some((DEFAULT_DOMAIN, None)),
        DomainArgument::Literal(literal) => {
            let (name, start, end) = string_literal_at_range(literal, content)?;
            is_domain_name(name).then_some((name, Some((start as usize, end as usize))))
        }
        DomainArgument::Unknown => None,
    }
}

/// Record the translation key and domain a `trans()` call names, for the
/// type engine to confirm that its receiver is a translator.  The key is
/// recorded in the domain the call names, so a call whose domain is not a
/// literal records none.
pub(super) fn record_translator_sites(
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let (message, domain) = translation_arguments(argument_list, "id");
    let Some((domain, domain_range)) = translation_domain(domain, ctx.content) else {
        return;
    };
    if let Some((message, start, end)) =
        message.and_then(|message| resolved_string_literal(message, ctx.content))
        && !message.trim().is_empty()
    {
        ctx.typed_receiver_sites.push(TypedReceiverSite {
            start: start as u32,
            end: end as u32,
            key: translation_key(domain, message),
            is_write: false,
            is_optional: false,
            guards: 0,
            receiver: ReceiverClass::Translator,
        });
    }
    if let Some((start, end)) = domain_range {
        ctx.typed_receiver_sites.push(TypedReceiverSite {
            start: start as u32,
            end: end as u32,
            key: domain.to_string(),
            is_write: false,
            is_optional: false,
            guards: 0,
            receiver: ReceiverClass::TranslatorDomain,
        });
    }
}

/// Emit the translation key and domain a message translated later names:
/// `new TranslatableMessage('key', [], 'domain')` and `t('key', [], 'domain')`.
pub(super) fn push_translatable_spans(
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let (message, domain) = translation_arguments(argument_list, "message");
    let Some((domain, domain_range)) = translation_domain(domain, ctx.content) else {
        return;
    };
    if let Some((message, start, end)) =
        message.and_then(|message| resolved_string_literal(message, ctx.content))
        && !message.trim().is_empty()
    {
        ctx.spans.push(SymbolSpan {
            start: start as u32,
            end: end as u32,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::SymfonyTranslation,
                key: translation_key(domain, message),
                is_write: false,
                is_optional: false,
            },
        });
    }
    if let Some((start, end)) = domain_range {
        ctx.spans.push(SymbolSpan {
            start: start as u32,
            end: end as u32,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::TranslationDomain,
                key: domain.to_string(),
                is_write: false,
                is_optional: false,
            },
        });
    }
}
