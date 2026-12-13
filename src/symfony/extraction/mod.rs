//! The names Symfony takes as strings in PHP: service IDs, container
//! parameters, route names, translation keys and domains, Twig templates,
//! the configuration keys a bundle's schema declares, the data-class
//! properties a form type's fields map to, event names and the listener
//! methods that subscribe to them, Messenger bus names, and serializer
//! groups.  The Messenger handlers a class registers are recorded beside
//! them.
//!
//! The configurator functions (`service('app.mailer')`, `param('app.name')`),
//! the `#[Autowire]`, `#[Route]`, `#[Template]`, `#[AsEventListener]`,
//! `#[AsMessageHandler]`, and serializer `#[Groups]` and `#[Context]`
//! attributes, `TranslatableMessage`, `BusNameStamp`,
//! and `t()` are recognised by their resolved name.  A method call names
//! one only on the right receiver, which the type engine confirms (see
//! [`crate::symbol_map::extraction::receiver_method`]); what a declaring
//! call says its name is, and the calls whose arguments only Symfony reads
//! (`trans()`, a configurator's `class()`, `import()`, `namePrefix()`), are
//! recorded here.

use mago_span::HasSpan;
use mago_syntax::cst::*;

use super::facts::{
    ContainerValueSite, EventConstantKey, FileFacts, MessengerHandlerSite, RouteImport,
    ServiceDecoration,
};
use crate::atom::bytes_to_str;
use crate::symbol_map::extraction::ExtractionCtx;
use crate::symbol_map::extraction::string_spans::push_string_key_span;
use crate::symbol_map::{SYMFONY_CONTAINER_CONFIGURATOR_NS, StringKeyKind};

mod attributes;
mod container;
mod events;
mod routes;
mod translations;

use attributes::{
    emit_autowire_attribute_spans, emit_serializer_group_spans, emit_symfony_config_tree_spans,
    emit_symfony_form_field_spans, emit_template_attribute_span, record_serializer_context_sites,
};
use container::{
    note_symfony_kernel_class, record_configurator_placeholders, record_configured_class,
    record_configured_decoration, record_configured_parent,
};
pub(crate) use container::{placeholder_arguments_from, record_symfony_declared_value};
pub(crate) use events::message_class;
use events::{emit_messenger_handler_sites, emit_symfony_listener_spans};
pub(crate) use routes::{
    RouteDeclaration, RouteName, note_route_configurator_assignment,
    note_routing_configurator_parameter, push_route_spans, record_symfony_unreadable_routes,
    route_declarations, symfony_route_name_prefix,
};
use routes::{emit_symfony_route_spans, record_route_import, record_route_name_prefix};
use translations::{push_translatable_spans, record_translator_sites};

const CONFIGURATOR_NS: &str = SYMFONY_CONTAINER_CONFIGURATOR_NS;
const AUTOWIRE_ATTRIBUTE: &str = "Symfony\\Component\\DependencyInjection\\Attribute\\Autowire";
const TRANSLATABLE_MESSAGE: &str = "Symfony\\Component\\Translation\\TranslatableMessage";
const TRANSLATE_FUNCTION: &str = "Symfony\\Component\\Translation\\t";
const AS_EVENT_LISTENER: &str = "Symfony\\Component\\EventDispatcher\\Attribute\\AsEventListener";
const AS_MESSAGE_HANDLER: &str = "Symfony\\Component\\Messenger\\Attribute\\AsMessageHandler";
const BUS_NAME_STAMP: &str = "Symfony\\Component\\Messenger\\Stamp\\BusNameStamp";
const ROUTE_ATTRIBUTES: [&str; 2] = [
    "Symfony\\Component\\Routing\\Attribute\\Route",
    "Symfony\\Component\\Routing\\Annotation\\Route",
];

/// What the walk keeps for Symfony while it reads a file.
#[derive(Default)]
pub(crate) struct ExtractionState {
    /// The Messenger handlers the file's `#[AsMessageHandler]` attributes
    /// register.
    pub(crate) messenger_handlers: Vec<MessengerHandlerSite>,
    /// The event subscriptions keyed by a class constant.
    pub(crate) event_constant_keys: Vec<EventConstantKey>,
    /// The event subscriptions that list other than one listener.
    pub(crate) event_listener_lists: Vec<(u32, u32)>,
    /// What the file's PHP configurator calls declare a service or a
    /// parameter as.
    pub(crate) container_values: Vec<ContainerValueSite>,
    /// The services the file's PHP configurator calls say decorate another.
    pub(crate) service_decorations: Vec<ServiceDecoration>,
    /// Whether the file names anything from Symfony's container
    /// configurator namespace, checked once lazily.
    pub(crate) uses_configurators: Option<bool>,
    /// Likewise for Symfony's routing configurator namespace.
    pub(crate) uses_routing_configurators: Option<bool>,
    /// Whether the file imports the class of Symfony's `@Route` docblock
    /// annotation, checked once lazily.
    pub(crate) uses_route_annotations: Option<bool>,
    /// The parameters typed as Symfony's routing configurator, by name,
    /// whose `import()` loads routes from elsewhere.
    pub(crate) routing_configurator_params: Vec<String>,
    /// The variables holding a routing configurator, by name, with the
    /// name prefix the routes added on them take, or `None` when it is
    /// not written as a literal.  The latest assignment of a name wins.
    pub(crate) route_prefix_vars: Vec<(String, Option<String>)>,
    /// The routes the file loads from elsewhere, each with the offset of
    /// the `import()` call a later `namePrefix()` finds it by.
    pub(crate) route_imports: Vec<(u32, RouteImport)>,
}

impl ExtractionState {
    /// What the file's symbol map records for Symfony, once the walk is
    /// done.
    pub(crate) fn finish(mut self) -> FileFacts {
        self.container_values.sort_by_key(|site| site.start);
        FileFacts {
            messenger_handlers: self.messenger_handlers,
            event_constant_keys: self.event_constant_keys,
            event_listener_lists: self.event_listener_lists,
            container_values: self.container_values,
            service_decorations: self.service_decorations,
            route_imports: self
                .route_imports
                .into_iter()
                .map(|(_, import)| import)
                .collect(),
        }
    }
}

/// Record what a method call names that only Symfony reads from its
/// arguments: a translator's `trans()`, a configurator's `class()`,
/// `parent()` and `decorate()`, a routing configurator's `import()` and
/// `namePrefix()`, and the serializer groups and `%name%` placeholders an
/// argument holds.  Whether the call is done with, so the table of
/// receivers is not asked about it.
pub(crate) fn record_symfony_call_sites(
    object: &Expression<'_>,
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) -> bool {
    if !ctx.symfony {
        return false;
    }
    if member_name.eq_ignore_ascii_case("trans") {
        record_translator_sites(argument_list, ctx);
        return true;
    }
    if member_name.eq_ignore_ascii_case("class") {
        record_configured_class(object, argument_list, ctx);
        return true;
    }
    if member_name.eq_ignore_ascii_case("import") {
        record_route_import(object, argument_list, ctx);
        return true;
    }
    if member_name.eq_ignore_ascii_case("namePrefix") {
        record_route_name_prefix(object, argument_list, ctx);
        return true;
    }
    record_serializer_context_sites(member_name, argument_list, ctx);
    record_configurator_placeholders(member_name, argument_list, ctx);
    if member_name.eq_ignore_ascii_case("parent") {
        record_configured_parent(object, argument_list, ctx);
    } else if member_name.eq_ignore_ascii_case("decorate") {
        record_configured_decoration(object, argument_list, ctx);
    }
    false
}

/// Record what a class declares for Symfony: its routes, its form fields,
/// its configuration tree, its event listeners and Messenger handlers, and
/// what a kernel says about the project's names.
pub(crate) fn emit_symfony_class_spans(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    emit_symfony_route_spans(class, ctx);
    note_symfony_kernel_class(class, ctx);
    emit_symfony_form_field_spans(class, ctx);
    emit_symfony_config_tree_spans(class, ctx);
    emit_symfony_listener_spans(class, ctx);
    emit_messenger_handler_sites(class, ctx);
}

/// Record what an attribute resolved to `class_name` names for Symfony:
/// `#[Autowire(service: 'app.mailer')]` and `#[Autowire(param:
/// 'app.sender')]` inject a service or a parameter by name,
/// `#[Template('demo/index.html.twig')]` renders an action's result with a
/// template, and `#[Groups(['user:read'])]` puts a member in serializer
/// groups, which `#[Context]` and `#[MapRequestPayload]` name too.
pub(crate) fn emit_symfony_attribute_spans(
    class_name: &str,
    argument_list: &PartialArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if is_autowire_attribute(class_name) {
        emit_autowire_attribute_spans(argument_list, ctx);
    }
    if is_template_attribute(class_name) {
        emit_template_attribute_span(argument_list, ctx);
    }
    if ctx.symfony
        && let Some(attribute) = crate::symfony::serializer::groups_attribute(class_name)
    {
        emit_serializer_group_spans(attribute, argument_list, ctx);
    }
}

/// Whether `resolved` names Symfony's `TranslatableMessage`.
pub(crate) fn is_translatable_message(resolved: &str) -> bool {
    resolved
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(TRANSLATABLE_MESSAGE)
}

/// Whether `resolved` names Symfony's `t()` function.
pub(crate) fn is_translate_function(resolved: &str) -> bool {
    resolved
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(TRANSLATE_FUNCTION)
}

/// Emit the spans a `new TranslatableMessage(…)` names.
pub(crate) fn emit_symfony_instantiation_spans(
    class: &Expression<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.symfony {
        return;
    }
    let Expression::Identifier(identifier) = class else {
        return;
    };
    let written = bytes_to_str(identifier.value());
    let resolved = ctx
        .resolved_name_at(identifier.span().start.offset)
        .unwrap_or(written);
    if is_translatable_message(resolved) {
        push_translatable_spans(argument_list, ctx);
    } else if is_bus_name_stamp(resolved) {
        let bus = argument_list
            .arguments
            .iter()
            .find_map(|argument| match argument {
                Argument::Positional(positional) => Some(positional.value),
                Argument::Named(named) if named.name.value == b"busName" => Some(named.value),
                Argument::Named(_) => None,
            });
        if let Some(bus) = bus {
            push_string_key_span(
                StringKeyKind::MessengerBus,
                false,
                false,
                bus,
                ctx.content,
                &mut ctx.spans,
            );
        }
    }
}

/// Whether `resolved` names Messenger's `BusNameStamp`, which sends a
/// message down the bus its constructor names.
pub(crate) fn is_bus_name_stamp(resolved: &str) -> bool {
    resolved
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(BUS_NAME_STAMP)
}

/// Whether `resolved` names Symfony's `#[AsEventListener]`.
pub(crate) fn is_event_listener_attribute(resolved: &str) -> bool {
    resolved
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(AS_EVENT_LISTENER)
}

/// Whether `resolved` names Messenger's `#[AsMessageHandler]`.
pub(crate) fn is_message_handler_attribute(resolved: &str) -> bool {
    resolved
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(AS_MESSAGE_HANDLER)
}

/// Whether the file names anything from one of Symfony's configurator
/// namespaces, which a receiver has to be a class of for `set()`,
/// `alias()`, `decorate()`, or `add()` to declare or name a service or a
/// route.  Those method names are common enough elsewhere
/// (`$session->set('cart', …)`, `$collection->add('x')`) that recording
/// every call for the type engine would make every such file one the
/// declared names are looked for in.  A file without resolved names is not
/// judged.
pub(crate) fn uses_symfony_configurators(namespace: &str, ctx: &mut ExtractionCtx<'_>) -> bool {
    let resolved_names = ctx.resolved_names;
    let slot = if namespace == CONFIGURATOR_NS {
        &mut ctx.symfony_state.uses_configurators
    } else {
        &mut ctx.symfony_state.uses_routing_configurators
    };
    *slot.get_or_insert_with(|| {
        resolved_names.is_none_or(|names| {
            names.iter().any(|(_, name, _)| {
                name.get(..namespace.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(namespace))
            })
        })
    })
}

/// The kind of name a PHP configurator function takes in its first
/// argument: `service('app.mailer')`, `service_closure('app.mailer')`, and
/// `param('app.sender')`.
pub(crate) fn configurator_function_kind(resolved: &str) -> Option<StringKeyKind> {
    let prefix = resolved.get(..CONFIGURATOR_NS.len())?;
    if !prefix.eq_ignore_ascii_case(CONFIGURATOR_NS) {
        return None;
    }
    let name = &resolved[CONFIGURATOR_NS.len()..];
    if name.eq_ignore_ascii_case("service") || name.eq_ignore_ascii_case("service_closure") {
        Some(StringKeyKind::ServiceId)
    } else if name.eq_ignore_ascii_case("env") {
        Some(StringKeyKind::Env)
    } else if name.eq_ignore_ascii_case("param") {
        Some(StringKeyKind::ContainerParameter)
    } else {
        None
    }
}

/// Emit the span a configurator function call names, when the call
/// resolves to one.
pub(crate) fn emit_symfony_function_call_span(
    name_offset: u32,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.symfony {
        return;
    }
    let Some(resolved) = ctx.resolved_name_at(name_offset) else {
        return;
    };
    if is_translate_function(resolved) {
        push_translatable_spans(argument_list, ctx);
        return;
    }
    let Some(kind) = configurator_function_kind(resolved) else {
        return;
    };
    if let Some(Argument::Positional(argument)) = argument_list.arguments.iter().next() {
        push_string_key_span(
            kind,
            false,
            false,
            argument.value,
            ctx.content,
            &mut ctx.spans,
        );
    }
}

/// Whether `class_name`, as resolved, is Symfony's `#[Autowire]`.
pub(crate) fn is_autowire_attribute(class_name: &str) -> bool {
    class_name
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(AUTOWIRE_ATTRIBUTE)
}

/// Whether `class_name`, as resolved, is Symfony's `#[Template]`.
pub(crate) fn is_template_attribute(class_name: &str) -> bool {
    class_name
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(crate::twig::TEMPLATE_ATTRIBUTE)
}

/// Whether `class_name`, as resolved, is Symfony's `#[Route]`, under its
/// current name or the `Annotation` one older applications import.
pub(crate) fn is_route_attribute(class_name: &str) -> bool {
    let class_name = class_name.trim_start_matches('\\');
    ROUTE_ATTRIBUTES
        .iter()
        .any(|route| class_name.eq_ignore_ascii_case(route))
}

#[cfg(test)]
mod tests;
