//! Completion of the names only Symfony reads: a form field from its form
//! type's data class (see [`super::forms`]), a form option from the options
//! the type accepts (see [`super::form_options`]), a serializer group in a
//! string the symbol map reads as one (see [`super::serializer`]), an
//! `%env()%` placeholder, a translation key from the domain it is looked
//! up in, and the names in YAML and XML configuration.
//!
//! In YAML and XML configuration the line before the cursor says it: an `@`
//! starts a service reference, an unclosed `%` a parameter placeholder, and
//! a handful of XML attributes take a service ID.  An event or a bus is
//! read by the same scan of the file the symbol map makes (see
//! [`super::tags`] and [`super::messenger`]), and a configuration key in
//! `config/packages/` from the keys declared under the one it is nested in
//! (see [`super::config_tree`]).
//!
//! A translation key is completed from the domain it is looked up in.  In
//! PHP that is read from the symbol map, whose site for the string being
//! edited records it, and is the default domain while the call does not
//! parse yet.

use tower_lsp_server::gen_lsp_types::{CompletionResponse, Position};

use super::extraction::{
    configurator_function_kind, is_autowire_attribute, is_bus_name_stamp,
    is_event_listener_attribute, is_message_handler_attribute, is_template_attribute,
    is_translatable_message, is_translate_function, placeholder_arguments_from,
};
use super::translations::{DEFAULT_DOMAIN, split_translation_key};
use crate::Backend;
use crate::completion::framework_string_keys::{OfferedMethods, trailing_name};
use crate::completion::source::code_context::CodeContext;
use crate::completion::source::string_call::detect_string_call_context;
use crate::completion::string_keys::{ArgumentSlot, string_key_response};
use crate::symbol_map::{StringKeyKind, SymbolKind};
use crate::text_position::position_to_offset;
use crate::types::FileContext;

impl Backend {
    /// Complete what only Symfony reads from a PHP string literal: a form
    /// field, a serializer group, or an `%env()%` placeholder a
    /// configurator call passes.
    pub(crate) fn symfony_php_string_completion(
        &self,
        uri: &str,
        content: &str,
        literal_start: usize,
        position: Position,
        code: &CodeContext<'_>,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        if !self.is_symfony_project() {
            return None;
        }
        let cursor = position_to_offset(content, position) as usize;
        if let Some(response) =
            self.symfony_form_field_completion(content, literal_start, cursor, position, ctx)
        {
            return Some(response);
        }
        if let Some(response) = self.symfony_serializer_group_completion(
            uri,
            content,
            literal_start,
            cursor,
            position,
            ctx,
        ) {
            return Some(response);
        }
        let literal = content.get(literal_start..cursor)?;
        if literal.contains("%env(")
            && let Some((StringKeyKind::Env, start)) = open_placeholder(literal)
            && let Some(call) = detect_string_call_context(content, cursor, code)
            && let Some(subject) = call.subject.as_deref()
            && placeholder_arguments_from(&call.method_name)
                .is_some_and(|from| call.arg_index >= from)
            && self.receiver_key_for(
                subject,
                (
                    crate::symbol_map::ReceiverClass::ConfiguratorEnv,
                    &call.method_name,
                    call.arg_index,
                ),
                content,
                cursor,
                ctx,
            ) == Some(StringKeyKind::Env)
        {
            return self.declared_key_response(
                uri,
                StringKeyKind::Env,
                content,
                literal_start + start,
                cursor,
                position,
            );
        }
        None
    }

    /// Complete a form field from the properties of the form type's data
    /// class, when the string starting at `literal_start` is one the form
    /// type's `buildForm()` names a field by (see
    /// [`crate::symfony::forms`]).
    fn symfony_form_field_completion(
        &self,
        content: &str,
        literal_start: usize,
        cursor: usize,
        position: Position,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        // Only a form type is worth parsing the buffer for.
        if !content.contains("buildForm") {
            return None;
        }
        let start = literal_start as u32;
        let data_class =
            crate::parser::with_parsed_program(content, "symfony_form_fields", |program, _| {
                let class = class_at(program.statements.iter(), start)?;
                let resolve = |written: &str, offset: u32| ctx.resolve_name_at(written, offset);
                let form = crate::symfony::forms::form_fields(class, &resolve)?;
                form.fields
                    .iter()
                    .any(|(field_start, field_end)| {
                        *field_start == start && cursor as u32 <= *field_end
                    })
                    .then(|| resolve(form.data_class.0, form.data_class.1))
            })?;

        let loaders = self.file_loaders(ctx);
        let class = (loaders.resolved_class_loader())(crate::Fqn::new(&data_class))?;
        let mut properties: Vec<String> = class
            .properties
            .iter()
            .filter(|property| !property.is_static)
            .map(|property| property.name.trim_start_matches('$').to_string())
            .collect();
        properties.sort_unstable();
        properties.dedup();
        let prefix = content.get(literal_start..cursor)?.as_bytes();
        properties.retain(|name| {
            name.as_bytes()
                .get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        });
        string_key_response(
            properties,
            tower_lsp_server::gen_lsp_types::CompletionItemKind::Property,
            content,
            literal_start,
            position,
        )
    }

    /// Complete a serializer group, in a string the symbol map reads as one
    /// (see [`crate::symfony::serializer`]), once the type engine confirms
    /// the receiver of a serializer call.
    fn symfony_serializer_group_completion(
        &self,
        uri: &str,
        content: &str,
        literal_start: usize,
        cursor: usize,
        position: Position,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        // `#[Groups]`, a `groups` key, or `AbstractNormalizer::GROUPS`.
        let bytes = content.as_bytes();
        if memchr::memmem::find(bytes, b"roups").is_none()
            && memchr::memmem::find(bytes, b"GROUPS").is_none()
        {
            return None;
        }
        let start = literal_start as u32;
        let loaders = self.file_loaders(ctx);
        let resolve = |written: &str, offset: u32| ctx.resolve_name_at(written, offset);
        let names_group = crate::parser::with_parsed_program(
            content,
            "symfony_serializer_groups",
            |program, content| {
                let strings = crate::symfony::serializer::group_strings(program, &resolve);
                let string = strings
                    .iter()
                    .find(|string| string.start == start && cursor as u32 <= string.end)?;
                let Some((receiver, class)) = string.receiver else {
                    return Some(());
                };
                let var_ctx =
                    loaders.var_ctx_at(content, mago_span::HasSpan::span(receiver).start.offset);
                let ty = crate::type_engine::variable::iterable_elements::resolve_expression_type(
                    receiver, &var_ctx,
                )?;
                class
                    .targets()
                    .iter()
                    .any(|(fqn, _)| {
                        crate::class_lookup::is_subtype_of_named(
                            &ty,
                            fqn,
                            loaders.resolved_class_loader(),
                        )
                    })
                    .then_some(())
            },
        );
        names_group?;
        self.declared_key_response(
            uri,
            StringKeyKind::SerializerGroup,
            content,
            literal_start,
            cursor,
            position,
        )
    }

    /// Complete an option of a form type, in the options array a call
    /// passes the type (see [`crate::symfony::form_options`]).  The options
    /// the array already sets are left out.
    pub(crate) fn try_symfony_form_option_completion(
        &self,
        content: &str,
        position: Position,
        code: &CodeContext<'_>,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        let cursor = position_to_offset(content, position) as usize;
        let (quote, _) = code.open_string?;
        let literal_start = quote + 1;
        let start = literal_start as u32;
        let (options, _, others) = self.form_options_at(content, ctx, |string| {
            string.start == start && cursor as u32 <= string.end
        })?;
        let prefix = content.get(literal_start..cursor)?.as_bytes();
        let names: Vec<String> = options
            .names()
            .into_iter()
            .filter(|name| !others.contains(name))
            .filter(|name| {
                name.as_bytes()
                    .get(..prefix.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            })
            .collect();
        string_key_response(
            names,
            tower_lsp_server::gen_lsp_types::CompletionItemKind::Property,
            content,
            literal_start,
            position,
        )
    }

    /// The messages the project declares in the domain the translation key
    /// whose string starts at `literal_start` is looked up in.
    pub(crate) fn symfony_translation_messages_at(
        &self,
        uri: &str,
        content: &str,
        literal_start: usize,
    ) -> Vec<String> {
        let domain = self.translation_domain_at(uri, content, literal_start);
        self.symfony_translation_messages(&domain)
    }

    /// The domain the translation key whose string starts at
    /// `literal_start` is looked up in, as the file's symbol map recorded
    /// it, or the default domain when it has no record of the string.
    fn translation_domain_at(&self, uri: &str, content: &str, literal_start: usize) -> String {
        let start = literal_start as u32;
        let recorded = self
            .symbol_map_for(uri)
            .filter(|map| map.matches_source(content))
            .and_then(|map| {
                let span_key = map.spans.iter().find_map(|span| match &span.kind {
                    SymbolKind::StringKey {
                        kind: StringKeyKind::SymfonyTranslation,
                        key,
                        ..
                    } if span.start == start => Some(key.clone()),
                    _ => None,
                });
                span_key.or_else(|| {
                    map.typed_receiver_sites
                        .iter()
                        .find(|site| {
                            site.start == start
                                && site.receiver == crate::symbol_map::ReceiverClass::Translator
                        })
                        .map(|site| site.key.clone())
                })
            });
        recorded.map_or_else(
            || DEFAULT_DOMAIN.to_string(),
            |key| split_translation_key(&key).0.to_string(),
        )
    }

    /// Complete the name of a method a service definition's `calls:` names
    /// with the public methods of the service's class.
    pub(crate) fn service_call_completion(
        &self,
        uri: &str,
        content: &str,
        cursor: usize,
        position: Position,
    ) -> Option<CompletionResponse> {
        let site = crate::symfony::service_calls::call_site_at(uri, content, cursor)?;
        let classes = if let Some(id) = site.class.strip_prefix('@') {
            self.symfony_service_classes(id)
        } else {
            vec![crate::atom::atom(&site.class)]
        };
        let offered = if site.is_static {
            OfferedMethods::Static
        } else {
            OfferedMethods::Instance
        };
        self.public_method_response(&classes, content, site.start, cursor, position, offered)
    }

    /// Complete a service reference or parameter placeholder in a YAML or
    /// XML configuration file, a constraint's option in a validation
    /// mapping, an event, a bus, a method a service definition calls, or a
    /// bundle's configuration key.
    pub(crate) fn symfony_resource_completion(
        &self,
        uri: &str,
        content: &str,
        cursor: usize,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_symfony_project() {
            return None;
        }
        let config_uri = self.symfony_config_uri(uri);
        let config = config_uri.as_ref();
        let (kind, prefix_start) = if super::validation::is_validation_mapping_uri(config)
            && let Some((constraint, start, given)) =
                super::validation::option_key_at(config, content, cursor)
        {
            // An option of a constraint, which the constraint's class
            // names; the options it is already given are left out.
            let options = self.constraint_options(&constraint)?;
            let prefix = content.get(start..cursor)?.as_bytes();
            let names: Vec<String> = options
                .offered()
                .filter(|name| !given.iter().any(|given| given == name))
                .filter(|name| {
                    name.as_bytes()
                        .get(..prefix.len())
                        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
                })
                .map(str::to_string)
                .collect();
            return string_key_response(
                names,
                tower_lsp_server::gen_lsp_types::CompletionItemKind::Property,
                content,
                start,
                position,
            );
        } else if super::resources::is_container_config_uri(config) {
            if let Some(response) = self.service_call_completion(config, content, cursor, position)
            {
                return Some(response);
            }
            match config_slot_at(config, content, cursor)
                .or_else(|| resource_key_at(content, cursor))
            {
                Some(found) => found,
                None if super::config_tree::is_bundle_config_uri(config) => {
                    let (parent, start) =
                        super::config_tree::config_key_completion(content, cursor)?;
                    let declared = self.declared_names(StringKeyKind::SymfonyConfigKey);
                    let children = super::config_tree::child_keys(&declared, &parent);
                    return self.string_key_names_response(
                        StringKeyKind::SymfonyConfigKey,
                        children,
                        content,
                        start,
                        cursor,
                        position,
                    );
                }
                None => return None,
            }
        } else {
            return None;
        };
        self.declared_key_response(uri, kind, content, prefix_start, cursor, position)
    }
}

/// What a string a Symfony attribute is given names, and where the name in
/// it starts, or `None` when `attribute` is none of Symfony's:
/// `#[Autowire]`'s `service:` a service, `param:` a parameter, and its
/// value an `@id` service reference or a `%name%` placeholder; a
/// `#[Template]`'s `template:` a template; an `#[AsEventListener]`'s
/// `event:` an event, in Symfony only, since Drupal never honours the
/// attribute; an `#[AsMessageHandler]`'s `bus:` a bus.
pub(crate) fn attribute_argument_key(
    attribute: &str,
    slot: ArgumentSlot<'_>,
    literal: &str,
    literal_start: usize,
    is_symfony: bool,
) -> Option<Option<(StringKeyKind, usize)>> {
    if is_template_attribute(attribute) {
        return Some(
            matches!(
                slot,
                ArgumentSlot::Named("template") | ArgumentSlot::Positional(0)
            )
            .then_some((StringKeyKind::TwigTemplate, literal_start)),
        );
    }
    if is_event_listener_attribute(attribute) {
        return Some(
            (is_symfony
                && matches!(
                    slot,
                    ArgumentSlot::Named("event") | ArgumentSlot::Positional(0)
                ))
            .then_some((StringKeyKind::SymfonyEvent, literal_start)),
        );
    }
    if is_message_handler_attribute(attribute) {
        return Some(
            matches!(
                slot,
                ArgumentSlot::Named("bus") | ArgumentSlot::Positional(0)
            )
            .then_some((StringKeyKind::MessengerBus, literal_start)),
        );
    }
    if !is_autowire_attribute(attribute) {
        return None;
    }
    Some(match slot {
        ArgumentSlot::Named("service") => Some((StringKeyKind::ServiceId, literal_start)),
        ArgumentSlot::Named("env") if is_symfony => Some((
            StringKeyKind::Env,
            literal_start + env_prefix_start(literal),
        )),
        ArgumentSlot::Named("param") => Some((StringKeyKind::ContainerParameter, literal_start)),
        ArgumentSlot::Named("value") | ArgumentSlot::Positional(0) => {
            if literal.starts_with('@') && !literal.starts_with("@@") {
                Some((StringKeyKind::ServiceId, literal_start + 1))
            } else {
                open_placeholder(literal).map(|(kind, start)| (kind, literal_start + start))
            }
        }
        _ => None,
    })
}

/// What the argument `index` of `new class(…)` names for Symfony: a
/// `BusNameStamp`'s bus, or a `TranslatableMessage`'s key and domain.
pub(crate) fn instantiation_argument_key(class: &str, index: usize) -> Option<StringKeyKind> {
    if index == 0 && is_bus_name_stamp(class) {
        return Some(StringKeyKind::MessengerBus);
    }
    translation_argument_key(is_translatable_message(class), index)
}

/// What the argument `index` of a call of `function` names for Symfony: a
/// configurator function's name, or a `t()` call's key and domain.
pub(crate) fn function_argument_key(function: &str, index: usize) -> Option<StringKeyKind> {
    if index == 0
        && let Some(kind) = configurator_function_kind(function)
    {
        return Some(kind);
    }
    translation_argument_key(is_translate_function(function), index)
}

/// What the argument `index` of something that `translates` names: the key
/// first, the domain third.
fn translation_argument_key(translates: bool, index: usize) -> Option<StringKeyKind> {
    match index {
        0 if translates => Some(StringKeyKind::SymfonyTranslation),
        2 if translates => Some(StringKeyKind::TranslationDomain),
        _ => None,
    }
}

/// Where the name of a `%placeholder%` the end of `text` is inside starts.
fn open_placeholder(text: &str) -> Option<(StringKeyKind, usize)> {
    let percents = text.bytes().filter(|byte| *byte == b'%').count();
    if percents % 2 == 0 {
        return None;
    }
    let start = text.rfind('%')? + 1;
    if let Some(expr) = text[start..].strip_prefix("env(") {
        Some((StringKeyKind::Env, start + 4 + env_prefix_start(expr)))
    } else {
        Some((StringKeyKind::ContainerParameter, start))
    }
}

fn env_prefix_start(expr: &str) -> usize {
    expr.rfind(':').map_or(0, |at| at + 1)
}

/// The event a listener tag subscribes to, or the bus a handler tag or the
/// Messenger configuration reads, being typed at `cursor`, and where it
/// starts.  A bus a key declares is not completed: it is a new name.
fn config_slot_at(uri: &str, content: &str, cursor: usize) -> Option<(StringKeyKind, usize)> {
    let mut slots = crate::symfony::tags::tag_slots(uri, content);
    slots.extend(crate::symfony::messenger::bus_slots(uri, content));
    slots
        .into_iter()
        .find(|slot| {
            slot.start <= cursor
                && cursor <= slot.end
                && (slot.kind == StringKeyKind::SymfonyEvent || !slot.is_write)
        })
        .map(|slot| (slot.kind, slot.start))
}

/// The service reference or parameter placeholder being typed at `cursor`
/// in a YAML or XML line, and where the name in it starts.
pub(crate) fn resource_key_at(content: &str, cursor: usize) -> Option<(StringKeyKind, usize)> {
    let line_start = content[..cursor].rfind('\n').map_or(0, |index| index + 1);
    let line = &content[line_start..cursor];
    let is_name_byte =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-');

    if let Some((kind, start)) = open_placeholder(line)
        && line[start..].bytes().all(is_name_byte)
    {
        return Some((kind, line_start + start));
    }

    let name_start = line
        .bytes()
        .rposition(|byte| !is_name_byte(byte))
        .map_or(0, |index| index + 1);
    let before = &line[..name_start];
    let before = before
        .strip_suffix(['?', '!'])
        .filter(|rest| rest.ends_with('@'))
        .unwrap_or(before);
    if let Some(at) = before.strip_suffix('@') {
        let opens_value = at.is_empty() || at.ends_with([' ', '\'', '"', '[', ',', '{', '\t']);
        return opens_value.then_some((StringKeyKind::ServiceId, line_start + name_start));
    }

    // An XML attribute that takes a service ID.
    let attribute = before.strip_suffix('"')?.strip_suffix('=')?;
    let attribute = trailing_name(attribute.trim_end());
    let takes_service = match attribute {
        "alias" | "decorates" | "parent" | "service" => true,
        "id" => {
            let tag = &line[line.rfind('<')?..];
            tag.starts_with("<argument") && tag.contains("type=\"service\"")
        }
        _ => false,
    };
    takes_service.then_some((StringKeyKind::ServiceId, line_start + name_start))
}

/// The class whose body holds `offset`, among `statements` and the
/// namespaces they declare.
fn class_at<'p, 'a>(
    statements: impl Iterator<Item = &'p mago_syntax::cst::Statement<'a>>,
    offset: u32,
) -> Option<&'p mago_syntax::cst::Class<'a>>
where
    'a: 'p,
{
    use mago_span::HasSpan;
    use mago_syntax::cst::Statement;
    for statement in statements {
        match statement {
            Statement::Class(class) if class.span().has_offset(offset) => return Some(class),
            Statement::Namespace(namespace) if namespace.span().has_offset(offset) => {
                return class_at(namespace.statements().iter(), offset);
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key being typed where `|` is, and the name typed so far.
    fn at(content: &str) -> Option<(StringKeyKind, String)> {
        let cursor = content.find('|').unwrap();
        let content = content.replacen('|', "", 1);
        let (kind, start) = resource_key_at(&content, cursor)?;
        Some((kind, content[start..cursor].to_string()))
    }

    #[test]
    fn yaml_references_and_placeholders_are_recognised() {
        assert_eq!(
            at("    arguments: ['@app.ma|']"),
            Some((StringKeyKind::ServiceId, "app.ma".to_string()))
        );
        assert_eq!(
            at("    arguments: ['@?app.|']"),
            Some((StringKeyKind::ServiceId, "app.".to_string()))
        );
        assert_eq!(
            at("    dir: '%kernel.pro|"),
            Some((StringKeyKind::ContainerParameter, "kernel.pro".to_string()))
        );
        assert_eq!(at("    email: 'me@exam|'"), None);
        assert_eq!(at("    done: '%app.x%/ab|'"), None);
    }

    #[test]
    fn xml_attributes_that_take_a_service_are_recognised() {
        assert_eq!(
            at(r#"<service id="b" alias="app.m|"#),
            Some((StringKeyKind::ServiceId, "app.m".to_string()))
        );
        assert_eq!(
            at(r#"<argument type="service" id="app.|"#),
            Some((StringKeyKind::ServiceId, "app.".to_string()))
        );
        assert_eq!(at(r#"<service id="app.|"#), None);
    }
}
