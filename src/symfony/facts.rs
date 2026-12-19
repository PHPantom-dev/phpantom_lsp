//! What a file's symbol map records for Symfony beside its spans.

use crate::atom::Atom;

/// What a file's symbol map records for Symfony.
#[derive(Debug, Clone, Default)]
pub(crate) struct FileFacts {
    /// The Messenger handlers the file's `#[AsMessageHandler]` attributes
    /// register.  Empty for every file that declares none.
    pub(crate) messenger_handlers: Vec<MessengerHandlerSite>,
    /// The event subscriptions the file's subscribers key by a class
    /// constant, in the order each subscriber's map is read.  Empty for
    /// every file that has none.
    pub(crate) event_constant_keys: Vec<EventConstantKey>,
    /// The event subscriptions whose value lists other than one listener
    /// (`[['onEvent', 10], ['onOther']]`), by where their key starts, with
    /// how many it lists.  Every other subscription names one.
    pub(crate) event_listener_lists: Vec<(u32, u32)>,
    /// The classes, aliases, and values the file's service and container
    /// parameter declarations give, sorted by `start`.  Empty for every file
    /// that declares none.
    pub(crate) container_values: Vec<ContainerValueSite>,
    /// The services the file's declarations say decorate another, in
    /// source order.  Empty for every file that declares none.
    pub(crate) service_decorations: Vec<ServiceDecoration>,
    /// The routes the file loads from elsewhere, and the ones it declares
    /// in a way that cannot be read, including every route of a kernel
    /// that loads them itself or a router configured to load them from
    /// elsewhere.  Empty for every file that does neither.
    pub(crate) route_imports: Vec<RouteImport>,
}

impl FileFacts {
    /// Whether the file declares a name of a kind `enabled` takes by more
    /// than a span: a Messenger handler, a route import, a decoration, or
    /// an event subscription keyed by a class constant.
    pub(crate) fn declares_names(
        &self,
        enabled: &impl Fn(crate::symbol_map::StringKeyKind) -> bool,
    ) -> bool {
        use crate::symbol_map::StringKeyKind;
        (!self.messenger_handlers.is_empty() && enabled(StringKeyKind::MessengerBus))
            || (!self.route_imports.is_empty() && enabled(StringKeyKind::SymfonyRoute))
            || (!self.service_decorations.is_empty() && enabled(StringKeyKind::ServiceId))
            || (!self.event_constant_keys.is_empty() && enabled(StringKeyKind::SymfonyEvent))
    }

    /// Whether the file keys an event subscription by a class constant.
    pub(crate) fn keys_events_by_constant(&self) -> bool {
        !self.event_constant_keys.is_empty()
    }

    /// How many listeners the event subscription whose key starts at
    /// `start` names.
    pub(crate) fn event_listeners_at(&self, start: u32) -> usize {
        self.event_listener_lists
            .iter()
            .find(|(key, _)| *key == start)
            .map_or(1, |(_, listeners)| *listeners as usize)
    }

    /// Record that the file's routes cannot all be read: a router that
    /// loads them from somewhere else than the routing files is a loader
    /// whose routes cannot be read.
    pub(crate) fn note_unreadable_routes(&mut self) {
        self.route_imports.push(RouteImport {
            resource: None,
            loader: None,
            name_prefix: String::new(),
        });
    }

    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        self.messenger_handlers.capacity() * size_of::<MessengerHandlerSite>()
            + self.event_constant_keys.capacity() * size_of::<EventConstantKey>()
            + self.event_listener_lists.capacity() * size_of::<(u32, u32)>()
            + self.container_values.capacity() * size_of::<ContainerValueSite>()
            + self.service_decorations.capacity() * size_of::<ServiceDecoration>()
            + self.route_imports.capacity() * size_of::<RouteImport>()
    }
}

/// A Symfony Messenger handler: a method an `#[AsMessageHandler]` registers
/// for a message class.  Symfony takes the message from the attribute's
/// `handles:`, else from the type of the method's first parameter, one
/// handler per class of a union.
///
/// Kept in a side table rather than as a span, since a handler is a fact
/// about a class rather than about a string at a cursor: the code lenses
/// that link a message and its handlers read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MessengerHandlerSite {
    /// The handler class, fully qualified.
    pub handler: Atom,
    /// The method that handles the message.
    pub method: Atom,
    /// The message class, fully qualified.
    pub message: Atom,
}

/// An event subscription keyed by a class constant
/// (`KernelEvents::REQUEST => 'onRequest'`), which declares the event name
/// the constant holds.
///
/// Kept in a side table rather than as a span, since the name is only
/// known once the constant's class is loaded, which is left to the lookups
/// that ask for event names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EventConstantKey {
    /// The byte range of the whole key, `KernelEvents::REQUEST`.
    pub start: u32,
    pub end: u32,
    /// The class the key names, fully qualified without a leading `\`.
    pub class: Atom,
    pub constant: Atom,
}

/// What a Symfony service or container parameter declaration says about the
/// value it declares, keyed back to the declaration's span (or, for a PHP
/// configurator, its still-to-be-confirmed site) by `start`.
///
/// Kept beside the spans rather than in them, since only the declarations
/// that give a class, an alias, or a value have one, and only the type
/// engine reads it: `$container->get('app.mailer')` is the class the
/// service is built from, and `getParameter('app.sender')` the type of the
/// parameter's value.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ContainerValueSite {
    /// Byte offset of the declared name's first character, matching the
    /// declaration's [`SymbolKind::StringKey`](crate::symbol_map::SymbolKind::StringKey) span or
    /// [`TypedReceiverSite`](crate::symbol_map::TypedReceiverSite).
    pub start: u32,
    /// What the declaration gives.
    pub value: ContainerValue,
}

/// The value a container declaration gives, read by the kind of name it
/// turns out to declare.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ContainerValue {
    /// A class name, fully qualified: the class a service is built from, or
    /// a parameter's string value that could name one.  A whole `%name%`
    /// placeholder is the value of the parameter `name`, as a service's
    /// class and as a parameter's value alike.
    Class(Atom),
    /// The service an alias points at.
    Alias(Atom),
    /// The service a child definition inherits from, whose class it is
    /// built from unless it names one of its own.
    Parent(Atom),
    /// The type of a parameter's value, generalized (`'en'` is a `string`).
    Type(crate::php_type::PhpType),
    /// A generic class with its type arguments, which a service is built
    /// from: a Sylius resource's repository with the resource's model.
    Specialised(crate::php_type::PhpType),
}

/// A service that decorates another: the container returns the decorator
/// for the decorated ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ServiceDecoration {
    /// The decorator's own service ID, a class name without the leading
    /// `\` when the ID is spelled as one.
    pub decorator: Atom,
    /// The ID it decorates, spelled the same way.
    pub decorated: Atom,
}

/// Symfony routes a file loads from somewhere else: the `resource:` of a
/// routing YAML entry, an XML `<import>`, or a PHP configurator's
/// `import()`.
///
/// A file that declares routes it cannot be read for (a `#[Route]` whose
/// name is a constant, a configurator collection whose prefix is not a
/// literal) records one with no `resource`, which is how an import that
/// cannot be followed reads as well: the names under its `name_prefix`
/// are unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RouteImport {
    /// What the import loads, as written, or `None` when it is not written
    /// as a literal.
    pub resource: Option<String>,
    /// The loader the import names with its `type`, as written.
    pub loader: Option<String>,
    /// What the import puts in front of the name of every route it loads.
    pub name_prefix: String,
}
