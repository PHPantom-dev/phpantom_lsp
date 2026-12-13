//! The string keys a method call names only on the right receiver, for
//! every framework: `get()` on a container, `generate()` on a URL
//! generator, `trans()` on a translator, `render()` on a controller or
//! Twig, `dispatch()` on an event dispatcher or Magento's event manager.
//! Those names are far too common to claim on sight, and the receiver's
//! spelling does not settle what it is (`$container` may be anything), so
//! each call is recorded as a [`TypedReceiverSite`] for the type engine to
//! confirm (see [`receiver_method`]).
//!
//! A lookup the file is written to do without (inside a `try` that catches
//! the miss, or on a router or Twig environment the file builds itself) is
//! marked as such here too, and so are the attribute helpers the
//! frameworks' extractors share.

use super::*;
use crate::parser::resolved_string_literal;
use crate::symbol_map::{ReceiverClass, ReceiverFrameworks, StringKeyKind};

/// What a method call names in its positional argument `index`, when its
/// receiver turns out to be the right class: the receiver it needs, and
/// whether the call declares the name rather than reading it.
///
/// Shared by the symbol map and completion, so the two cannot disagree
/// about which calls name what.  Kept allocation-free: it runs on every
/// method call in every file of a Symfony project.
pub(crate) fn receiver_method(member_name: &str, index: usize) -> Option<(ReceiverClass, bool)> {
    // Every name below starts with one of these, so most method calls are
    // turned away on a single byte.
    if !matches!(
        member_name.as_bytes().first().map(u8::to_ascii_lowercase),
        Some(
            b'g' | b'h'
                | b's'
                | b'a'
                | b'd'
                | b'r'
                | b't'
                | b'p'
                | b'f'
                | b'c'
                | b'l'
                | b'i'
                | b'_'
        )
    ) {
        return None;
    }
    let is = |name: &str| member_name.eq_ignore_ascii_case(name);
    match index {
        0 if is("get") || is("has") => Some((ReceiverClass::ContainerLookup, false)),
        0 if is("register") || is("autowire") || is("setDefinition") || is("setAlias") => {
            Some((ReceiverClass::ContainerBuilder, true))
        }
        1 if is("setAlias") => Some((ReceiverClass::ContainerBuilder, false)),
        // Symfony's container builder and Drupal's entity type manager both
        // have these two, each for its own kind of name.
        0 if is("getDefinition") || is("hasDefinition") => {
            Some((ReceiverClass::DefinitionLookup, false))
        }
        0 if is("findDefinition")
            || is("removeDefinition")
            || is("getAlias")
            || is("hasAlias")
            || is("removeAlias") =>
        {
            Some((ReceiverClass::ContainerBuilder, false))
        }
        0 if is("generateUrl") || is("redirectToRoute") => {
            Some((ReceiverClass::ControllerRouting, false))
        }
        0 if is("generate") || is("generateAbsolute") || is("generateFromRoute") => {
            Some((ReceiverClass::UrlGenerator, false))
        }
        0 if is("setRedirect") => Some((ReceiverClass::FormRedirect, false)),
        0 if is("redirect") => Some((ReceiverClass::RouteRedirect, false)),
        0 if is("checkNamedRoute") => Some((ReceiverClass::AccessCheck, false)),
        0 if is("getRouteByName") => Some((ReceiverClass::RouteLookup, false)),
        3 if is("generateFromCurrent") => Some((ReceiverClass::UrlGenerator, false)),
        0 if is("add") => Some((ReceiverClass::RoutingConfigurator, true)),
        0 if is("getParameter") || is("hasParameter") => {
            Some((ReceiverClass::ParameterHolder, false))
        }
        0 if is("setParameter") => Some((ReceiverClass::ParameterHolder, true)),
        0 if is("set") => Some((ReceiverClass::ConfiguratorSet, true)),
        // `alias('app.mailer', 'app.smtp_mailer')` declares the first name
        // as another one for the second, a service or a route.
        0 if is("alias") => Some((ReceiverClass::ConfiguratorAlias, true)),
        1 if is("alias") => Some((ReceiverClass::ConfiguratorAlias, false)),
        0 if is("decorate") || is("parent") => Some((ReceiverClass::ServiceConfigurator, false)),
        0 if is("trans") => Some((ReceiverClass::Translator, false)),
        2 if is("trans") => Some((ReceiverClass::TranslatorDomain, false)),
        0 if is("translate") => Some((ReceiverClass::YiiTranslator, false)),
        0 if is("render")
            || is("renderView")
            || is("renderBlock")
            || is("renderBlockView")
            || is("stream")
            || is("display") =>
        {
            Some((ReceiverClass::TemplateRenderer, false))
        }
        0 if is("addGlobal") => Some((ReceiverClass::TwigGlobals, true)),
        0 if is("htmlTemplate") || is("textTemplate") => {
            Some((ReceiverClass::TemplatedEmail, false))
        }
        1 if is("dispatch") => Some((ReceiverClass::EventDispatcher, false)),
        0 if is("dispatch") => Some((ReceiverClass::MagentoEventManager, false)),
        0 if is("getValue") || is("isSetFlag") => Some((ReceiverClass::MagentoScopeConfig, false)),
        0 if is("getUrl") => Some((ReceiverClass::MagentoUrlBuilder, false)),
        0 if is("setPath") => Some((ReceiverClass::MagentoRedirect, false)),
        0 if is("_redirect") => Some((ReceiverClass::MagentoActionRedirect, false)),
        0 if is("getBlock") => Some((ReceiverClass::MagentoLayout, false)),
        0 if is("getChildBlock") => Some((ReceiverClass::MagentoChildBlock, false)),
        1 if is("getChildBlock") => Some((ReceiverClass::MagentoLayoutChild, false)),
        0 if is("getChildHtml") => Some((ReceiverClass::MagentoChildHtml, false)),
        0 if is("addHandle") => Some((ReceiverClass::MagentoLayoutHandles, false)),
        0 if is("isEnabled") || is("isOutputEnabled") || is("getDir") => {
            Some((ReceiverClass::MagentoModules, false))
        }
        1 if is("getModuleDir") => Some((ReceiverClass::MagentoModules, false)),
        0 if is("isAllowed") => Some((ReceiverClass::MagentoAuthorization, false)),
        0 if is("getTable") || is("getTableName") => Some((ReceiverClass::MagentoTables, false)),
        0 if is("_init") => Some((ReceiverClass::MagentoResourceTable, false)),
        0 if is("create") => Some((ReceiverClass::MagentoObjectManager, false)),
        1 if is("_init") => Some((ReceiverClass::MagentoResourceIdField, false)),
        0 if is("getStorage")
            || is("getAccessControlHandler")
            || is("getViewBuilder")
            || is("getListBuilder")
            || is("getFormObject")
            || is("getRouteProviders")
            || is("hasHandler")
            || is("getHandler") =>
        {
            Some((ReceiverClass::EntityTypeManager, false))
        }
        0 if is("hasPermission") => Some((ReceiverClass::PermissionCheck, false)),
        0 if is("createInstance") => Some((ReceiverClass::PluginManager, false)),
        0 if is("addConstraint") => Some((ReceiverClass::ConstraintTarget, false)),
        0 if is("getEditable") || is("loadMultiple") => Some((ReceiverClass::ConfigFactory, false)),
        0 if is("config") => Some((ReceiverClass::ConfigShortcut, false)),
        0 if is("grantPermission") || is("revokePermission") => {
            Some((ReceiverClass::RolePermissions, false))
        }
        0 if is("addListener") => Some((ReceiverClass::EventListeners, true)),
        0 if is("removeListener")
            || is("hasListeners")
            || is("getListeners")
            || is("getListenerPriority") =>
        {
            Some((ReceiverClass::EventListeners, false))
        }
        _ => None,
    }
}

/// Record the service IDs and parameter names a method call may name, for
/// the type engine to confirm against its receiver, and what a configurator
/// call declares one as.
pub(crate) fn record_receiver_sites(
    object: &Expression<'_>,
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.service_container && !ctx.twig && !ctx.yii && !ctx.magento {
        return;
    }
    // Only Drupal's config factory has a method starting with `l` the
    // table names, so elsewhere the one byte still turns those away.
    if !ctx.drupal && matches!(member_name.as_bytes().first(), Some(b'l' | b'L')) {
        return;
    }
    // A Yii translator's ID is recorded with the category it is looked up
    // in, which the table below cannot read.
    if ctx.yii && member_name.eq_ignore_ascii_case("translate") {
        record_yii_translator_sites(object, argument_list, ctx);
        return;
    }
    if member_name.eq_ignore_ascii_case("context") {
        record_twig_email_context(object, argument_list, ctx);
        return;
    }
    if record_symfony_call_sites(object, member_name, argument_list, ctx) {
        return;
    }
    // A Yii `generateFromCurrent()` takes its fallback route fourth.
    for (index, argument) in argument_list.arguments.iter().take(4).enumerate() {
        let Argument::Positional(argument) = argument else {
            break;
        };
        let Some((receiver, is_write)) = receiver_method(member_name, index) else {
            continue;
        };
        // Outside Symfony, only the calls of the framework the project uses
        // are left: Twig's own `render()`, Yii's URL generator, or a Drupal
        // container lookup.  Only Symfony declares services, parameters and
        // events in PHP; in Drupal a `setParameter()` is far more often a
        // validator's or a query's than the container's.
        let frameworks = ReceiverFrameworks {
            laravel: false,
            service_container: if is_write {
                ctx.symfony
            } else {
                ctx.service_container
            },
            symfony: ctx.symfony,
            twig: ctx.twig,
            yii: ctx.yii,
            drupal: ctx.drupal,
            magento: ctx.magento,
        };
        if !receiver.names_any(|kind| frameworks.enables(kind)) {
            continue;
        }
        let namespaces = receiver.configurator_namespaces();
        if !namespaces.is_empty()
            && !namespaces
                .iter()
                .any(|namespace| uses_symfony_configurators(namespace, ctx))
        {
            continue;
        }
        let Some((key, start, end)) = resolved_string_literal(argument.value, ctx.content) else {
            // A parameter set under a name built at runtime declares every
            // name its literal start begins, which the pattern stands for.
            if receiver == ReceiverClass::ParameterHolder && is_write {
                let span = argument.value.span();
                ctx.typed_receiver_sites.push(TypedReceiverSite {
                    start: span.start.offset,
                    end: span.end.offset,
                    key: format!("{}*", literal_name_prefix(argument.value, ctx.content)),
                    is_write,
                    is_optional: false,
                    guards: 0,
                    receiver,
                });
            }
            continue;
        };
        // Nothing but a Symfony container sets a parameter in the
        // application's own `app.` namespace, so the call declares it
        // whether or not its receiver's type is known.
        if receiver == ReceiverClass::ParameterHolder && is_write && key.starts_with("app.") {
            ctx.spans.push(SymbolSpan {
                start: start as u32,
                end: end as u32,
                kind: SymbolKind::StringKey {
                    kind: StringKeyKind::ContainerParameter,
                    key: key.to_string(),
                    is_write,
                    is_optional: false,
                },
            });
            record_symfony_declared_value(receiver, member_name, start as u32, argument_list, ctx);
            continue;
        }
        // `render('…')` is common enough elsewhere that only a string that
        // looks like a template is worth asking the type engine about.
        if key.is_empty()
            || (receiver.names_twig_templates()
                && !crate::twig::looks_like_template_name(key))
            || (receiver == ReceiverClass::TwigGlobals
                && !crate::twig::is_twig_variable_name(key))
            // So is `getValue('…')`, and a configuration path has a `/`.
            || (receiver == ReceiverClass::MagentoScopeConfig && !key.contains('/'))
            // And an ACL resource is a module's.
            || (receiver == ReceiverClass::MagentoAuthorization
                && !crate::magento::acl::is_resource_id(key))
            // And a table or a column is a plain name.
            || (receiver.names_magento_tables() && !crate::magento::db_schema::is_db_name(key))
            // And what Magento's object manager builds is a class's name,
            // which is all a `get()` can name where nothing else is read.
            || (!receiver.names_any(|kind| {
                kind != StringKeyKind::MagentoObjectType && frameworks.enables(kind)
            }) && !crate::magento::xml_names::is_class_name(key.trim_start_matches('\\')))
        {
            continue;
        }
        // A route added or aliased on a collection takes the collection's
        // name prefix.  The route an alias reads takes it only when the
        // collection declares that route, which is not told here, so under a
        // prefix it is left unread.
        let key = if receiver.declares_routes() {
            match symfony_route_name_prefix(object, ctx) {
                Some(prefix) if is_write => format!("{prefix}{key}"),
                Some(prefix) if prefix.is_empty() => key.to_string(),
                Some(_) => continue,
                None => {
                    if is_write {
                        record_symfony_unreadable_routes(String::new(), ctx);
                    }
                    continue;
                }
            }
        } else if receiver == ReceiverClass::MagentoResourceIdField {
            // A column is read in the table `_init()` takes first.
            let Some(Argument::Positional(table)) = argument_list.arguments.first() else {
                continue;
            };
            match resolved_string_literal(table.value, ctx.content) {
                Some((table, ..)) if crate::magento::db_schema::is_db_name(table) => {
                    crate::magento::db_schema::column_key(table, key)
                }
                _ => continue,
            }
        } else if receiver.names_magento_url_paths() {
            // A path is read with its parts filled in, and one that names
            // the current request's part names nothing.
            match crate::magento::routes::url_path_key(key) {
                Some(key) => key,
                None => continue,
            }
        } else {
            key.to_string()
        };
        // `has()` and `hasDefinition()` ask whether a name exists, and a
        // `get()` told what to do with an invalid reference, or a plugin
        // manager's `getDefinition()` told not to throw, may be told to do
        // without one.  So do a Magento module manager's `isEnabled()` and
        // `isOutputEnabled()`, which are how code asks whether an optional
        // module is installed.
        let is_optional = match receiver {
            ReceiverClass::ContainerLookup => {
                member_name.eq_ignore_ascii_case("has") || argument_list.arguments.len() > 1
            }
            ReceiverClass::DefinitionLookup => {
                member_name.eq_ignore_ascii_case("hasDefinition")
                    || argument_list.arguments.len() > 1
            }
            ReceiverClass::MagentoModules => {
                member_name.eq_ignore_ascii_case("isEnabled")
                    || member_name.eq_ignore_ascii_case("isOutputEnabled")
            }
            _ => false,
        };
        ctx.typed_receiver_sites.push(TypedReceiverSite {
            start: start as u32,
            end: end as u32,
            key,
            is_write,
            is_optional,
            guards: 0,
            receiver,
        });
        if !is_write {
            note_own_receiver_lookup(receiver, object, start as u32, ctx);
        }
        if receiver.names_twig_templates() {
            record_twig_render_context(receiver, object, member_name, argument_list, start, ctx);
        }
        if is_write {
            record_symfony_declared_value(receiver, member_name, start as u32, argument_list, ctx);
        }
    }
}

/// What a router or a Twig environment the file builds itself (`new
/// UrlGenerator($routes, …)`, `new Environment($loader)`) looks names up
/// in: the routes and templates the file gives it, not the application's.
/// The guard bit of the kind of name, when `class` is one of them.
fn own_names_of(class: &Expression<'_>, ctx: &ExtractionCtx<'_>) -> u8 {
    const ROUTERS: &[&str] = &[
        "Symfony\\Component\\Routing\\Router",
        "Symfony\\Component\\Routing\\Generator\\UrlGenerator",
        "Symfony\\Component\\Routing\\Generator\\CompiledUrlGenerator",
    ];
    const TWIG_ENVIRONMENT: &str = "Twig\\Environment";
    let Expression::Identifier(identifier) = class else {
        return 0;
    };
    let written = bytes_to_str(identifier.value());
    let resolved = ctx
        .resolved_name_at(identifier.span().start.offset)
        .unwrap_or(written)
        .trim_start_matches('\\');
    if ROUTERS
        .iter()
        .any(|router| resolved.eq_ignore_ascii_case(router))
    {
        crate::symbol_map::LookupGuards::ROUTE
    } else if resolved.eq_ignore_ascii_case(TWIG_ENVIRONMENT) {
        crate::symbol_map::LookupGuards::TEMPLATE
    } else {
        0
    }
}

/// Note a variable or property assigned a router or Twig environment the
/// file builds itself (see [`own_names_of`]).
pub(crate) fn note_own_receiver_assignment(assign: &Assignment<'_>, ctx: &mut ExtractionCtx<'_>) {
    if (!ctx.symfony && !ctx.twig) || !assign.operator.is_assign() {
        return;
    }
    let Expression::Instantiation(instantiation) = assign.rhs else {
        return;
    };
    let names = own_names_of(instantiation.class, ctx);
    if names == 0 {
        return;
    }
    let receiver = expr_to_subject_text(assign.lhs);
    if !receiver.is_empty() {
        ctx.own_receivers.push((receiver, names));
    }
}

/// Note a lookup whose `receiver` may be a router or Twig environment the
/// file builds itself, for [`apply_lookup_guards`] to tell once the whole
/// file is read.  A controller's own `render()` and `generateUrl()` never
/// are.
fn note_own_receiver_lookup(
    receiver: ReceiverClass,
    object: &Expression<'_>,
    start: u32,
    ctx: &mut ExtractionCtx<'_>,
) {
    let kind = match receiver {
        ReceiverClass::UrlGenerator => crate::symbol_map::LookupGuards::ROUTE,
        ReceiverClass::TemplateRenderer => crate::symbol_map::LookupGuards::TEMPLATE,
        _ => return,
    };
    let mut object = object;
    while let Expression::Parenthesized(inner) = object {
        object = inner.expression;
    }
    match object {
        Expression::Variable(Variable::Direct(variable)) if variable.name == b"$this" => {}
        // `(new UrlGenerator($routes, $context))->generate('x')`.
        Expression::Instantiation(instantiation) => {
            if own_names_of(instantiation.class, ctx) & kind != 0
                && let Some(site) = ctx
                    .typed_receiver_sites
                    .iter_mut()
                    .rev()
                    .find(|site| site.start == start)
            {
                site.guards |= kind;
            }
        }
        _ => {
            let text = expr_to_subject_text(object);
            if !text.is_empty() {
                ctx.own_receiver_lookups.push((start, text, kind));
            }
        }
    }
}

/// Note a `try` whose `catch` copes with a name its lookups miss: one that
/// catches the exception the lookup throws, or one of its parents.
pub(crate) fn note_lookup_guards(try_stmt: &Try<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.symfony && !ctx.twig {
        return;
    }
    let guards = try_stmt
        .catch_clauses
        .iter()
        .flat_map(|catch| hint_classes(&catch.hint, ctx))
        .fold(0, |guards, caught| {
            guards | crate::symbol_map::LookupGuards::caught_by(&caught)
        });
    if guards != 0 {
        let block = try_stmt.block.span();
        ctx.lookup_guards
            .push((block.start.offset, block.end.offset, guards));
    }
}

/// Mark the lookups the file is written to do without as such: the ones
/// inside a guarding `try` (see [`note_lookup_guards`]), and the ones on a
/// router or Twig environment the file builds itself.
pub(crate) fn apply_lookup_guards(ctx: &mut ExtractionCtx<'_>) {
    let own_receivers = std::mem::take(&mut ctx.own_receivers);
    let own_lookups = std::mem::take(&mut ctx.own_receiver_lookups);
    if ctx.lookup_guards.is_empty() && own_receivers.is_empty() {
        return;
    }
    let guards_at = |offset: u32| {
        ctx.lookup_guards
            .iter()
            .filter(|(start, end, _)| *start <= offset && offset < *end)
            .fold(0, |guards, (_, _, guard)| guards | guard)
    };
    for site in ctx.typed_receiver_sites.iter_mut() {
        if site.is_write {
            continue;
        }
        site.guards |= guards_at(site.start);
        site.guards |= own_lookups
            .iter()
            .filter(|(start, receiver, kind)| {
                *start == site.start
                    && own_receivers
                        .iter()
                        .any(|(own, names)| own == receiver && names & kind != 0)
            })
            .fold(0, |guards, (_, _, kind)| guards | kind);
    }
    if ctx.lookup_guards.is_empty() {
        return;
    }
    for span in ctx.spans.iter_mut() {
        if let SymbolKind::StringKey {
            kind,
            is_write: false,
            is_optional,
            ..
        } = &mut span.kind
            && kind.guard_bit() != 0
            && guards_at(span.start) & kind.guard_bit() != 0
        {
            *is_optional = true;
        }
    }
}

/// The literal text a name built at runtime starts with: the leftmost
/// literal of a concatenation (`'app.' . $key`), or nothing.
pub(crate) fn literal_name_prefix<'a>(value: &Expression<'a>, content: &str) -> &'a str {
    match value {
        Expression::Binary(binary) if binary.operator.is_concatenation() => {
            literal_name_prefix(binary.lhs, content)
        }
        Expression::Parenthesized(inner) => literal_name_prefix(inner.expression, content),
        _ => resolved_string_literal(value, content).map_or("", |(text, _, _)| text),
    }
}

#[cfg(any(feature = "symfony", feature = "twig"))]
/// The attributes among `attribute_lists` that resolve to `class_name`.
pub(crate) fn attributes_named<'e, 'a>(
    attribute_lists: &'e Sequence<'a, AttributeList<'a>>,
    class_name: &'e str,
    ctx: &'e ExtractionCtx<'_>,
) -> impl Iterator<Item = &'e Attribute<'a>> {
    attribute_lists
        .iter()
        .flat_map(|list| list.attributes.iter())
        .filter(move |attribute| {
            let written = bytes_to_str(attribute.name.value());
            ctx.resolved_name_at(attribute.name.span().start.offset)
                .unwrap_or(written)
                .trim_start_matches('\\')
                .eq_ignore_ascii_case(class_name)
        })
}

#[cfg(any(feature = "symfony", feature = "twig"))]
/// The arguments of `attribute`, each with the constructor parameter it is
/// passed to: a named one by its name, a positional one by its place in
/// `parameters`.
pub(crate) fn attribute_arguments<'e, 'a>(
    attribute: &'e Attribute<'a>,
    parameters: &[&'static str],
) -> Vec<(&'e str, &'e Expression<'a>)> {
    let Some(arguments) = &attribute.argument_list else {
        return Vec::new();
    };
    arguments
        .arguments
        .iter()
        .enumerate()
        .filter_map(|(index, argument)| match argument {
            PartialArgument::Named(named) => Some((bytes_to_str(named.name.value), named.value)),
            PartialArgument::Positional(positional) => parameters
                .get(index)
                .map(|parameter| (*parameter, positional.value)),
            _ => None,
        })
        .collect()
}

/// The classes a parameter type names: the class itself, each class of a
/// union, and the class behind a `?`.
pub(crate) fn hint_classes(hint: &Hint<'_>, ctx: &ExtractionCtx<'_>) -> Vec<String> {
    match hint {
        Hint::Identifier(identifier) => {
            let written = bytes_to_str(identifier.value());
            let resolved = ctx
                .resolved_name_at(identifier.span().start.offset)
                .unwrap_or(written);
            vec![resolved.trim_start_matches('\\').to_string()]
        }
        Hint::Nullable(nullable) => hint_classes(nullable.hint, ctx),
        Hint::Parenthesized(inner) => hint_classes(inner.hint, ctx),
        Hint::Union(union) => {
            let mut classes = hint_classes(union.left, ctx);
            classes.extend(hint_classes(union.right, ctx));
            classes
        }
        _ => Vec::new(),
    }
}
