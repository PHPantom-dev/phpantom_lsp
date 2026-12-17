use mago_span::HasSpan;
use mago_syntax::cst::*;

use super::{AS_EVENT_LISTENER, AS_MESSAGE_HANDLER};
use crate::atom::bytes_to_str;
use crate::parser::resolved_string_literal;
use crate::symbol_map::extraction::string_spans::push_string_key_span;
use crate::symbol_map::extraction::{
    ExtractionCtx, attribute_arguments, attributes_named, hint_classes, is_identifier,
};
use crate::symbol_map::{DocblockMemberRef, StringKeyKind, SubjectText, SymbolKind, SymbolSpan};
use crate::symfony::facts::{EventConstantKey, MessengerHandlerSite};

/// `AsEventListener`'s constructor parameters, in order.
const EVENT_LISTENER_PARAMETERS: &[&str] = &["event", "method", "priority", "dispatcher"];
/// `AsMessageHandler`'s constructor parameters, in order.
const MESSAGE_HANDLER_PARAMETERS: &[&str] = &[
    "bus",
    "fromTransport",
    "handles",
    "method",
    "priority",
    "sign",
];

/// Push a span for the method of the class `subject` a string names, as
/// the listener method an event subscription or a handler's `method:`
/// gives.  Symfony calls it on an instance of the class.
fn push_own_method_span(
    subject: &str,
    method: &Expression<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    let Some((name, start, end)) = resolved_string_literal(method, content) else {
        return;
    };
    if !is_identifier(name) {
        return;
    }
    spans.push(SymbolSpan {
        start: start as u32,
        end: end as u32,
        kind: SymbolKind::MemberAccess {
            subject_text: SubjectText::owned(subject.to_string()),
            member_name: crate::atom::atom(name),
            is_static: false,
            is_method_call: true,
            docblock_ref: DocblockMemberRef::No,
            is_array_callable: false,
            is_nullsafe: false,
            usage: crate::symbol_map::PropertyUse::Read,
        },
    });
}

/// Emit the event names a class's listeners subscribe to and the methods
/// they name: an `#[AsEventListener]` on the class or one of its methods,
/// and the event-to-method map a subscriber's `getSubscribedEvents()`
/// returns.  Each subscription declares the event name.
///
/// Drupal reads subscribers too, but never honours the attribute.
pub(super) fn emit_symfony_listener_spans(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.service_container {
        return;
    }
    // Rooted, so the class is not read again against the file's namespace
    // and imports.  Built once, and only for a class that names a listener.
    let subject_name = std::cell::OnceCell::new();
    let subject = || {
        subject_name
            .get_or_init(|| {
                ctx.resolved_name_at(class.name.span.start.offset)
                    .map(|fqn| format!("\\{}", fqn.trim_start_matches('\\')))
            })
            .clone()
    };
    let mut spans = Vec::new();
    let mut constant_keys = Vec::new();
    let mut listener_lists = Vec::new();
    if ctx.symfony {
        for attribute in attributes_named(&class.attribute_lists, AS_EVENT_LISTENER, ctx) {
            for (parameter, value) in attribute_arguments(attribute, EVENT_LISTENER_PARAMETERS) {
                match parameter {
                    "event" => push_event_span(value, ctx.content, &mut spans),
                    "method" => {
                        if let Some(subject) = subject() {
                            push_own_method_span(&subject, value, ctx.content, &mut spans);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    for member in class.members.iter() {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        // On a method, the method is the listener.
        if ctx.symfony {
            for attribute in attributes_named(&method.attribute_lists, AS_EVENT_LISTENER, ctx) {
                for (parameter, value) in attribute_arguments(attribute, EVENT_LISTENER_PARAMETERS)
                {
                    if parameter == "event" {
                        push_event_span(value, ctx.content, &mut spans);
                    }
                }
            }
        }
        if method.modifiers.contains_static()
            && method
                .name
                .value
                .eq_ignore_ascii_case(b"getSubscribedEvents")
            && let MethodBody::Concrete(body) = &method.body
        {
            let mut map = SubscriberMap {
                ctx: &*ctx,
                subject: subject(),
                spans: &mut spans,
                constant_keys: &mut constant_keys,
                listener_lists: &mut listener_lists,
            };
            map.read_body(body);
        }
    }
    ctx.spans.extend(spans);
    ctx.symfony_state.event_constant_keys.extend(constant_keys);
    ctx.symfony_state
        .event_listener_lists
        .extend(listener_lists);
}

/// Push the event name a listener subscribes to, when it is a string.
fn push_event_span(event: &Expression<'_>, content: &str, spans: &mut Vec<SymbolSpan>) {
    push_string_key_span(
        StringKeyKind::SymfonyEvent,
        true,
        false,
        event,
        content,
        spans,
    );
}

/// The reader of a subscriber's `getSubscribedEvents()`: each key an event
/// name, each value the method that listens to it, alone, with a priority
/// (`['onEvent', 10]`), or as a list of either.
struct SubscriberMap<'r, 'c> {
    ctx: &'r ExtractionCtx<'c>,
    /// The subscriber, rooted, so the class is not read again against the
    /// file's namespace and imports.
    subject: Option<String>,
    spans: &'r mut Vec<SymbolSpan>,
    constant_keys: &'r mut Vec<EventConstantKey>,
    /// Where each subscription that lists other than one listener starts,
    /// with how many it lists.
    listener_lists: &'r mut Vec<(u32, u32)>,
}

impl SubscriberMap<'_, '_> {
    /// Read the map the body builds: the literal it returns, and the
    /// literals and entries it assigns to the variable it returns
    /// (`$events[KEY][] = ['onEvent', 10];`), anywhere in the body.
    fn read_body(&mut self, body: &Block<'_>) {
        let mut returned = Vec::new();
        let mut assignments = Vec::new();
        collect_subscriber_map_writes(Node::Block(body), &mut returned, &mut assignments);
        for value in &returned {
            self.read_literal(value);
        }
        let returns = |variable: &Expression<'_>| {
            let Expression::Variable(Variable::Direct(variable)) = variable else {
                return false;
            };
            returned.iter().any(|value| {
                matches!(value, Expression::Variable(Variable::Direct(other)) if other.name == variable.name)
            })
        };
        for assignment in assignments {
            match assignment.lhs {
                // `$events = [...]`
                lhs if returns(lhs) => self.read_literal(assignment.rhs),
                // `$events[KEY] = ...`
                Expression::ArrayAccess(access) if returns(access.array) => {
                    self.read_subscription(access.index, assignment.rhs);
                }
                // `$events[KEY][] = ...`: one listener.
                Expression::ArrayAppend(append) => {
                    if let Expression::ArrayAccess(access) = append.array
                        && returns(access.array)
                    {
                        self.read_event(access.index);
                        self.read_listener(assignment.rhs);
                    }
                }
                _ => {}
            }
        }
    }

    /// Read a map written as a literal.
    fn read_literal(&mut self, events: &Expression<'_>) {
        let Some(entries) = crate::parser::array_literal_elements(events) else {
            return;
        };
        for entry in entries.iter() {
            if let ArrayElement::KeyValue(entry) = entry {
                self.read_subscription(entry.key, entry.value);
            }
        }
    }

    /// Read one subscription: the event its key names, and the methods
    /// that listen to it.
    fn read_subscription(&mut self, event: &Expression<'_>, listeners: &Expression<'_>) {
        let start = self.read_event(event);
        let Some(elements) = crate::parser::array_literal_elements(listeners) else {
            self.read_listener(listeners);
            return;
        };
        let mut values = elements.iter().filter_map(|element| match element {
            ArrayElement::Value(value) => Some(value.value),
            _ => None,
        });
        let listed = match values.next() {
            // `['onEvent', 10]`: the method, then its priority.
            Some(first @ Expression::Literal(Literal::String(_))) => {
                self.read_listener(first);
                return;
            }
            // `[['onEvent', 10], ['onOther']]`: one listener per entry.
            Some(first) => {
                let mut listed = 0;
                for listener in std::iter::once(first).chain(values) {
                    self.read_listener(listener);
                    listed += 1;
                }
                listed
            }
            None => 0,
        };
        if listed != 1
            && let Some(start) = start
        {
            self.listener_lists.push((start, listed));
        }
    }

    /// Read the event a key names: a string declares it outright, and a
    /// class constant (`KernelEvents::REQUEST`, `self::X`) declares the
    /// value the constant holds, once its class is loaded.  `X::class`
    /// names the event by its class, which no caller writes as a string.
    /// Gives where the declaration starts.
    fn read_event(&mut self, event: &Expression<'_>) -> Option<u32> {
        let written = self.spans.len();
        push_event_span(event, self.ctx.content, self.spans);
        if self.spans.len() > written {
            return self.spans.last().map(|span| span.start);
        }
        let Expression::Access(Access::ClassConstant(access)) = event else {
            return None;
        };
        let ClassLikeConstantSelector::Identifier(constant) = &access.constant else {
            return None;
        };
        if constant.value.eq_ignore_ascii_case(b"class") {
            return None;
        }
        let class = match access.class {
            Expression::Self_(_) | Expression::Static(_) => self
                .subject
                .as_deref()
                .map(|subject| subject.trim_start_matches('\\')),
            Expression::Identifier(identifier) => self
                .ctx
                .resolved_name_at(identifier.span().start.offset)
                .map(|fqn| fqn.trim_start_matches('\\')),
            _ => None,
        };
        let class = class?;
        let span = access.span();
        self.constant_keys.push(EventConstantKey {
            start: span.start.offset,
            end: span.end.offset,
            class: crate::atom::atom(class),
            constant: crate::atom::atom_bytes(constant.value),
        });
        Some(span.start.offset)
    }

    /// Read the method of one listener, `'onEvent'` or `['onEvent', 10]`.
    fn read_listener(&mut self, listener: &Expression<'_>) {
        let Some(subject) = &self.subject else {
            return;
        };
        let method = match crate::parser::array_literal_elements(listener) {
            Some(elements) => match elements.iter().next() {
                Some(ArrayElement::Value(value)) => value.value,
                _ => return,
            },
            None => listener,
        };
        push_own_method_span(subject, method, self.ctx.content, self.spans);
    }
}

/// Collect what a `getSubscribedEvents()` body returns and the plain
/// assignments it makes, leaving out the closures and classes it defines,
/// whose variables are their own.
fn collect_subscriber_map_writes<'a>(
    body: Node<'a, 'a>,
    returned: &mut Vec<&'a Expression<'a>>,
    assignments: &mut Vec<&'a Assignment<'a>>,
) {
    crate::parser::walk_nodes(body, |node| match node {
        Node::Closure(_)
        | Node::ArrowFunction(_)
        | Node::AnonymousClass(_)
        | Node::Function(_)
        | Node::Class(_) => false,
        Node::Return(statement) => {
            returned.extend(statement.value);
            false
        }
        Node::Assignment(assignment) => {
            if assignment.operator.is_assign() {
                assignments.push(assignment);
            }
            true
        }
        _ => true,
    });
}

/// Record the Messenger handlers a class's `#[AsMessageHandler]`
/// attributes register, and emit the bus each one names and the method a
/// class-level one names.
///
/// A class-level attribute registers the method its `method:` names,
/// `__invoke()` when it names none; one on a method registers that method.
/// The message is the attribute's `handles:`, else each class the method's
/// first parameter is typed with.
pub(super) fn emit_messenger_handler_sites(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.symfony {
        return;
    }
    let Some(handler) = ctx
        .resolved_name_at(class.name.span.start.offset)
        .map(|fqn| fqn.trim_start_matches('\\'))
    else {
        return;
    };
    let subject = format!("\\{handler}");
    let method_named = |name: &[u8]| {
        class.members.iter().find_map(|member| match member {
            ClassLikeMember::Method(method) if method.name.value.eq_ignore_ascii_case(name) => {
                Some(method)
            }
            _ => None,
        })
    };

    let mut spans = Vec::new();
    let mut sites = Vec::new();
    let mut register = |attribute: &Attribute<'_>,
                        method: Option<&Method<'_>>,
                        method_name: &str,
                        spans: &mut Vec<SymbolSpan>| {
        let mut handles = None;
        for (parameter, value) in attribute_arguments(attribute, MESSAGE_HANDLER_PARAMETERS) {
            match parameter {
                "bus" => push_string_key_span(
                    StringKeyKind::MessengerBus,
                    false,
                    false,
                    value,
                    ctx.content,
                    spans,
                ),
                "handles" => handles = Some(value),
                _ => {}
            }
        }
        let messages = match handles {
            Some(handles) => message_class(handles, ctx).into_iter().collect(),
            None => method
                .and_then(|method| method.parameter_list.parameters.iter().next())
                .and_then(|parameter| parameter.hint.as_ref())
                .map(|hint| hint_classes(hint, ctx))
                .unwrap_or_default(),
        };
        for message in messages {
            sites.push(MessengerHandlerSite {
                handler: crate::atom::atom(handler),
                method: crate::atom::atom(method_name),
                message: crate::atom::atom(&message),
            });
        }
    };

    for attribute in attributes_named(&class.attribute_lists, AS_MESSAGE_HANDLER, ctx) {
        let named = attribute_arguments(attribute, MESSAGE_HANDLER_PARAMETERS)
            .into_iter()
            .find(|(parameter, _)| *parameter == "method")
            .map(|(_, value)| value);
        if let Some(named) = named {
            push_own_method_span(&subject, named, ctx.content, &mut spans);
        }
        let method_name = named
            .and_then(|named| resolved_string_literal(named, ctx.content))
            .map_or("__invoke", |(name, _, _)| name);
        register(
            attribute,
            method_named(method_name.as_bytes()),
            method_name,
            &mut spans,
        );
    }
    for member in class.members.iter() {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        for attribute in attributes_named(&method.attribute_lists, AS_MESSAGE_HANDLER, ctx) {
            register(
                attribute,
                Some(method),
                bytes_to_str(method.name.value),
                &mut spans,
            );
        }
    }
    ctx.spans.extend(spans);
    ctx.symfony_state.messenger_handlers.extend(sites);
}

/// The message class a `handles:` names: `Foo::class`, or a class name
/// written out as a string.
pub(crate) fn message_class(handles: &Expression<'_>, ctx: &ExtractionCtx<'_>) -> Option<String> {
    if let Some(identifier) = crate::parser::class_fetch_identifier(handles) {
        let written = bytes_to_str(identifier.value());
        let resolved = ctx
            .resolved_name_at(identifier.span().start.offset)
            .unwrap_or(written);
        return Some(resolved.trim_start_matches('\\').to_string());
    }
    let (name, _, _) = resolved_string_literal(handles, ctx.content)?;
    let name = name.trim_start_matches('\\');
    (!name.is_empty()).then(|| name.to_string())
}
