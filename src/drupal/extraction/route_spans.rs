//! The Drupal routes a `#[Route]` attribute or a route builder declares, and
//! the route names and parameters calls read.

use super::permission_spans::push_requirements_permissions;
use crate::call_args::argument_at;
use crate::drupal::sites::{DeclaredParameter, DrupalRouteSite};
use crate::parser::resolved_string_literal;
use crate::symbol_map::extraction::attribute_arguments;
use crate::symbol_map::extraction::prelude::*;
use crate::symbol_map::extraction::string_spans::push_string_key_span;
use crate::symbol_map::{StringKeyKind, TypedReceiverSite};
use crate::symfony::extraction::{
    RouteDeclaration, RouteName, is_route_attribute, push_route_spans, route_declarations,
};

/// Record the routes the `#[Route]` attributes of a controller declare, the
/// way Drupal's attribute route discovery reads them.
///
/// Drupal looks for them in the classes under an extension's `Controller`
/// namespace.  A route on a method is named by its `name:`, after the name
/// of the class's own first `#[Route]`; one without a name is rejected.  A
/// class with no routes on its methods and an `__invoke()` is a single
/// action, and its own `#[Route]`s are its routes.  A method with exactly
/// one route is also reachable as `Class::method`, and a single-action
/// class with one route as `Class` and `Class::__invoke`: those aliases
/// have no text of their own, so they are kept beside the spans.
///
/// Drupal skips an abstract class but reads the routes its subclasses
/// inherit, so an abstract controller's routes are declared where they are
/// written, under its own prefix, and without aliases, whose class name
/// would be the subclass's.
///
/// Each placeholder of a route's path declares a parameter of the route,
/// the class route's path included, which comes before every method
/// route's.  A route is kept beside the spans with the method it
/// dispatches to, for its parameters to be upcast by (see
/// [`DrupalRouteSite`]); an abstract controller's are not, since that
/// method is the subclass's.
pub(crate) fn emit_drupal_route_attribute_spans(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.drupal {
        return;
    }
    let Some(fqn) = ctx
        .resolved_name_at(class.name.span.start.offset)
        .map(|fqn| fqn.trim_start_matches('\\'))
        .filter(|fqn| is_controller_class(fqn))
    else {
        return;
    };
    let is_abstract = class.modifiers.contains_abstract();
    // Drupal's discovery reads attributes only, never `@Route` annotations.
    let class_routes = route_declarations(&class.attribute_lists, None, class, ctx);
    let class_details = route_details(&class.attribute_lists, ctx);
    let mut spans: Vec<SymbolSpan> = class_details
        .iter()
        .flat_map(|details| details.permissions.iter().cloned())
        .collect();
    let prefix = match class_routes.first().map(|route| &route.name) {
        Some(RouteName::Literal(name, _, _)) => name.as_str(),
        _ => "",
    };
    let is_named = |route: &&RouteDeclaration| matches!(route.name, RouteName::Literal(..));
    let mut sites = Vec::new();
    let mut aliases = Vec::new();
    let mut route_count = 0usize;
    let mut any_method_route = false;
    let mut invokable = false;
    let mut fqcn_alias = false;
    for member in class.members.iter() {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        let method_name = bytes_to_str(method.name.value);
        let is_invoke = method_name.eq_ignore_ascii_case("__invoke");
        invokable |= is_invoke;
        let routes = route_declarations(&method.attribute_lists, None, class, ctx);
        let details = route_details(&method.attribute_lists, ctx);
        spans.extend(
            details
                .iter()
                .flat_map(|details| details.permissions.iter().cloned()),
        );
        any_method_route |= !routes.is_empty();
        let named = routes.iter().filter(is_named).count();
        route_count += named;
        fqcn_alias |= is_invoke && named > 0;
        if named == 1 {
            aliases.push(format!("{fqn}::{method_name}"));
        }
        for (route, own) in routes.iter().zip(&details) {
            let RouteName::Literal(name, _, _) = &route.name else {
                continue;
            };
            push_route_spans(
                route,
                prefix,
                None,
                StringKeyKind::DrupalRoute,
                &[],
                &mut spans,
            );
            sites.extend(attribute_route(
                &format!("{prefix}{name}"),
                class_details.first(),
                own,
                format!("{fqn}::{method_name}"),
                &mut spans,
            ));
        }
    }
    if !any_method_route && invokable && !is_abstract {
        for (route, own) in class_routes.iter().zip(&class_details) {
            let RouteName::Literal(name, _, _) = &route.name else {
                continue;
            };
            route_count += 1;
            fqcn_alias = true;
            push_route_spans(route, "", None, StringKeyKind::DrupalRoute, &[], &mut spans);
            sites.extend(attribute_route(
                name,
                None,
                own,
                format!("{fqn}::__invoke"),
                &mut spans,
            ));
        }
    }
    if fqcn_alias && route_count == 1 {
        aliases.push(fqn.to_string());
        aliases.push(format!("{fqn}::__invoke"));
    }
    if !is_abstract {
        for alias in aliases {
            if !ctx.drupal_state.route_aliases.contains(&alias) {
                ctx.drupal_state.route_aliases.push(alias);
            }
        }
        ctx.drupal_state.routes.extend(sites);
    }
    ctx.spans.extend(spans);
}

/// What a `#[Route]` gives besides its name: its path, as written with the
/// offset of its text, and the defaults and options Drupal upcasts the
/// route's parameters by.
#[derive(Default)]
struct RouteDetails {
    path: Option<(String, u32)>,
    /// Whether the path is written as something other than a literal.
    path_unreadable: bool,
    /// The parameters `options` declares, or `None` when it has no
    /// `parameters`.
    parameters: Option<Vec<DeclaredParameter>>,
    /// The `defaults` keys that are not Drupal's own, with whether each is
    /// `NULL`.
    defaults: Vec<(String, bool)>,
    title_callback: Option<String>,
    entity_view: Option<String>,
    entity_form: Option<String>,
    /// The spans of the permissions its `_permission` requirement names.
    permissions: Vec<SymbolSpan>,
}

/// The details of each `#[Route]` among `attribute_lists`, in the order
/// [`route_declarations`] reads them.
fn route_details(
    attribute_lists: &Sequence<'_, AttributeList<'_>>,
    ctx: &ExtractionCtx<'_>,
) -> Vec<RouteDetails> {
    let content = ctx.content;
    let literal = |value: &Expression<'_>| {
        resolved_string_literal(value, content).map(|(text, _, _)| text.to_string())
    };
    let mut found = Vec::new();
    for attribute in attribute_lists
        .iter()
        .flat_map(|list| list.attributes.iter())
    {
        let written = bytes_to_str(attribute.name.value());
        let resolved = ctx
            .resolved_name_at(attribute.name.span().start.offset)
            .unwrap_or(written);
        if !is_route_attribute(resolved) {
            continue;
        }
        let mut details = RouteDetails::default();
        for (parameter, value) in attribute_arguments(
            attribute,
            &["path", "name", "requirements", "options", "defaults"],
        ) {
            match parameter {
                "path" => match resolved_string_literal(value, content) {
                    Some((path, start, _)) => details.path = Some((path.to_string(), start as u32)),
                    None => details.path_unreadable = true,
                },
                "options" => {
                    details.parameters = array_entry(value, "parameters", content)
                        .map(|parameters| declared_parameters(parameters, content));
                }
                "defaults" => {
                    let default = |key: &str| array_entry(value, key, content).and_then(literal);
                    details.title_callback = default("_title_callback")
                        .and_then(|callback| crate::drupal::routing::handler_of(&callback));
                    details.entity_view = default("_entity_view")
                        .and_then(|view| crate::drupal::routing::entity_type_of(&view));
                    details.entity_form = default("_entity_form")
                        .and_then(|form| crate::drupal::routing::entity_type_of(&form));
                    details.defaults = default_values(value, content);
                }
                "requirements" => {
                    push_requirements_permissions(value, content, &mut details.permissions);
                }
                _ => {}
            }
        }
        found.push(details);
    }
    found
}

/// The route an attribute declares under `name`, dispatching to
/// `controller`, after the class route `globals`: the spans of the
/// parameters its path declares, pushed to `spans`, and the route, unless
/// its path is not all written out.
///
/// Drupal puts the class route's path in front of the route's, and lets the
/// route's own defaults and options replace the class route's key by key.
fn attribute_route(
    name: &str,
    globals: Option<&RouteDetails>,
    own: &RouteDetails,
    controller: String,
    spans: &mut Vec<SymbolSpan>,
) -> Option<DrupalRouteSite> {
    let mut path = String::new();
    let mut readable = true;
    for details in globals.into_iter().chain([own]) {
        readable &= !details.path_unreadable;
        let Some((written, start)) = &details.path else {
            continue;
        };
        for (from, to) in crate::drupal::routing::path_parameters(written) {
            spans.push(SymbolSpan {
                start: start + from as u32,
                end: start + to as u32,
                kind: SymbolKind::StringKey {
                    kind: StringKeyKind::DrupalRouteParameter,
                    key: crate::drupal::routing::route_parameter_key(name, &written[from..to]),
                    is_write: true,
                    is_optional: false,
                },
            });
        }
        path.push_str(written);
    }
    if !readable {
        return None;
    }
    let entity_view = own
        .entity_view
        .clone()
        .or_else(|| globals.and_then(|globals| globals.entity_view.clone()));
    let entity_form = own
        .entity_form
        .clone()
        .or_else(|| globals.and_then(|globals| globals.entity_form.clone()));
    let title_callback = own
        .title_callback
        .clone()
        .or_else(|| globals.and_then(|globals| globals.title_callback.clone()));
    let mut defaults = own.defaults.clone();
    for (name, is_null) in globals.iter().flat_map(|globals| &globals.defaults) {
        if !defaults.iter().any(|(own, _)| own == name) {
            defaults.push((name.clone(), *is_null));
        }
    }
    Some(DrupalRouteSite {
        name: name.to_string(),
        path,
        controller: Some(controller),
        title_callback,
        parameters: own
            .parameters
            .clone()
            .or_else(|| globals.and_then(|globals| globals.parameters.clone()))
            .unwrap_or_default(),
        defaults,
        entity_type: entity_view.or(entity_form),
    })
}

/// The value an array literal gives the string key `key`.
pub(super) fn array_entry<'a, 'arena>(
    array: &'a Expression<'arena>,
    key: &str,
    content: &str,
) -> Option<&'a Expression<'arena>> {
    crate::parser::array_literal_elements(array)?
        .iter()
        .find_map(|element| match element {
            ArrayElement::KeyValue(entry) => resolved_string_literal(entry.key, content)
                .filter(|(written, _, _)| *written == key)
                .map(|_| entry.value),
            _ => None,
        })
}

/// Each parameter an `options` array's `parameters` declares, with the
/// `type` it gives and whether it names its own converter.
fn declared_parameters(parameters: &Expression<'_>, content: &str) -> Vec<DeclaredParameter> {
    let Some(entries) = crate::parser::array_literal_elements(parameters) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|element| {
            let ArrayElement::KeyValue(entry) = element else {
                return None;
            };
            let (name, _, _) = resolved_string_literal(entry.key, content)?;
            let ty = array_entry(entry.value, "type", content)
                .and_then(|ty| resolved_string_literal(ty, content))
                .map(|(ty, _, _)| ty.to_string());
            let converted_otherwise = ["converter", "tempstore"]
                .iter()
                .any(|key| array_entry(entry.value, key, content).is_some());
            Some(DeclaredParameter {
                name: name.to_string(),
                ty,
                converted_otherwise,
            })
        })
        .collect()
}

/// The keys of a `defaults` array that are not Drupal's own, with whether
/// each is `NULL`.
fn default_values(defaults: &Expression<'_>, content: &str) -> Vec<(String, bool)> {
    let Some(entries) = crate::parser::array_literal_elements(defaults) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|element| {
            let ArrayElement::KeyValue(entry) = element else {
                return None;
            };
            let (name, _, _) = resolved_string_literal(entry.key, content)?;
            (!name.starts_with('_')).then(|| {
                (
                    name.to_string(),
                    matches!(entry.value, Expression::Literal(Literal::Null(_))),
                )
            })
        })
        .collect()
}

/// Whether `fqn` is a class under an extension's (or core's) `Controller`
/// namespace: `Drupal\<extension>\Controller\…`.
fn is_controller_class(fqn: &str) -> bool {
    let mut segments = fqn.trim_start_matches('\\').split('\\');
    segments.next() == Some("Drupal")
        && segments.next().is_some()
        && segments.next() == Some("Controller")
        && segments.next().is_some()
}

/// What a route builder names the route it adds: a name written out, or
/// the shape of one built from parts.
enum BuiltName {
    Literal(String, u32, u32),
    Pattern(String),
}

/// Record the routes a route builder adds: a class or trait whose file
/// uses Symfony's routing component, as the classes a routing file's
/// `route_callbacks` name, route subscribers, entity route providers, and
/// the traits they share do, or core's entity routing, as an entity route
/// provider that extends core's does.  `$collection->add(NAME, $route)`,
/// `$routes[NAME] = new Route(…)` (or a variable holding one), and an
/// array literal's `NAME => new Route(…)` add the route `NAME`: written
/// out, it is declared; built from parts, its shape is kept as a pattern.
/// A shape that does not start with written-out text stands for any route
/// under the extension's own prefix, which is where Drupal's own builders
/// put such routes.
pub(crate) fn emit_drupal_route_builder_spans(
    members: &Sequence<'_, ClassLikeMember<'_>>,
    name_offset: u32,
    ctx: &mut ExtractionCtx<'_>,
) {
    // An entity route provider that extends core's renames the routes it
    // inherits with `$routes->add('node.add', $route)`, and needs no
    // Symfony import to do it.
    if !ctx.drupal
        || !(ctx.content.contains("Symfony\\Component\\Routing\\")
            || ctx.content.contains("Drupal\\Core\\Entity\\Routing\\"))
    {
        return;
    }
    let mut found = BuilderSites::default();
    for member in members.iter() {
        if let ClassLikeMember::Method(method) = member {
            mago_syntax::walker::Walker::walk_method(&BuilderWalker, method, &mut found);
        }
    }
    let is_route_class = |class: &Expression<'_>| {
        let Expression::Identifier(identifier) = class else {
            return false;
        };
        ctx.resolved_name_at(identifier.span().start.offset)
            .unwrap_or_else(|| bytes_to_str(identifier.value()))
            .trim_start_matches('\\')
            .eq_ignore_ascii_case("Symfony\\Component\\Routing\\Route")
    };
    let route_variables: Vec<&[u8]> = found
        .route_variables
        .iter()
        .filter(|(_, class)| is_route_class(class))
        .map(|(name, _)| *name)
        .collect();
    let holds_route = |value: &Expression<'_>| match value {
        Expression::Instantiation(instantiation) => is_route_class(instantiation.class),
        Expression::Variable(Variable::Direct(variable)) => {
            route_variables.contains(&variable.name)
        }
        _ => false,
    };
    // A route collection's `add()` takes the route second: a `new Route`,
    // or a variable or a call holding one (`static::getEntryPointRoute()`),
    // a parameter included, which the file alone cannot type.  Any other
    // `add()` adds something else.
    let mut names: Vec<&Expression<'_>> = found
        .added
        .into_iter()
        .filter(|(_, route)| {
            holds_route(route)
                || matches!(
                    route,
                    Expression::Variable(Variable::Direct(_)) | Expression::Call(_)
                )
        })
        .map(|(name, _)| name)
        .collect();
    names.extend(
        found
            .keyed
            .into_iter()
            .filter(|(_, value)| holds_route(value))
            .map(|(name, _)| name),
    );
    let extension = ctx.resolved_name_at(name_offset).and_then(extension_of);
    for name in names {
        match built_name(name, ctx.content) {
            BuiltName::Literal(key, start, end) => ctx.spans.push(SymbolSpan {
                start,
                end,
                kind: SymbolKind::StringKey {
                    kind: StringKeyKind::DrupalRoute,
                    key,
                    is_write: true,
                    is_optional: false,
                },
            }),
            BuiltName::Pattern(pattern) => {
                let pattern = if pattern.starts_with('*') {
                    let Some(extension) = extension else {
                        continue;
                    };
                    format!("{extension}.*")
                } else {
                    pattern
                };
                if !ctx.drupal_state.route_patterns.contains(&pattern) {
                    ctx.drupal_state.route_patterns.push(pattern);
                }
            }
        }
    }
}

/// The calls, assignments, and array entries of a route builder's methods
/// that may add a route.
#[derive(Default)]
struct BuilderSites<'ast, 'arena> {
    /// The first two arguments of each `->add()` with two or more.
    added: Vec<(&'ast Expression<'arena>, &'ast Expression<'arena>)>,
    /// The key and the value of each `$routes[KEY] = VALUE` and each
    /// `KEY => VALUE` array entry.
    keyed: Vec<(&'ast Expression<'arena>, &'ast Expression<'arena>)>,
    /// Each variable assigned a `new Class(…)`, with the class.
    route_variables: Vec<(&'arena [u8], &'ast Expression<'arena>)>,
}

struct BuilderWalker;

impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, BuilderSites<'ast, 'arena>>
    for BuilderWalker
{
    crate::ast_walk::iterative_binary_walk!(BuilderSites<'ast, 'arena>);

    fn walk_in_method_call(
        &self,
        call: &'ast MethodCall<'arena>,
        found: &mut BuilderSites<'ast, 'arena>,
    ) {
        let ClassLikeMemberSelector::Identifier(name) = &call.method else {
            return;
        };
        let arguments = &call.argument_list.arguments;
        if name.value.eq_ignore_ascii_case(b"add")
            && let (Some(Argument::Positional(first)), Some(Argument::Positional(second))) =
                (arguments.first(), arguments.get(1))
        {
            found.added.push((first.value, second.value));
        }
    }

    fn walk_in_assignment(
        &self,
        assignment: &'ast Assignment<'arena>,
        found: &mut BuilderSites<'ast, 'arena>,
    ) {
        match (assignment.lhs, assignment.rhs) {
            (Expression::ArrayAccess(access), value) => found.keyed.push((access.index, value)),
            (
                Expression::Variable(Variable::Direct(variable)),
                Expression::Instantiation(instantiation),
            ) => found
                .route_variables
                .push((variable.name, instantiation.class)),
            _ => {}
        }
    }

    fn walk_in_array(&self, array: &'ast Array<'arena>, found: &mut BuilderSites<'ast, 'arena>) {
        push_keyed_entries(array.elements.iter(), found);
    }

    fn walk_in_legacy_array(
        &self,
        array: &'ast LegacyArray<'arena>,
        found: &mut BuilderSites<'ast, 'arena>,
    ) {
        push_keyed_entries(array.elements.iter(), found);
    }
}

/// Record each `KEY => VALUE` entry of an array literal.
fn push_keyed_entries<'ast, 'arena>(
    elements: impl Iterator<Item = &'ast ArrayElement<'arena>>,
    found: &mut BuilderSites<'ast, 'arena>,
) where
    'arena: 'ast,
{
    for element in elements {
        if let ArrayElement::KeyValue(entry) = element {
            found.keyed.push((entry.key, entry.value));
        }
    }
}

/// The name a route builder gives a route: written out, or the shape of
/// the parts it is built from.
fn built_name(expression: &Expression<'_>, content: &str) -> BuiltName {
    if let Some((key, start, end)) = resolved_string_literal(expression, content) {
        return BuiltName::Literal(key.to_string(), start as u32, end as u32);
    }
    BuiltName::Pattern(name_shape(expression))
}

/// The shape of the name `expression` builds: its text where it is a
/// string, `*` where it is anything else (`search.view_*`).
pub(crate) fn name_shape(expression: &Expression<'_>) -> String {
    let mut pattern = String::new();
    push_name_parts(expression, &mut pattern);
    pattern
}

/// Append the shape of `expression` to `pattern`: its text where it is a
/// string, `*` where it is anything else.
pub(super) fn push_name_parts(expression: &Expression<'_>, pattern: &mut String) {
    let unknown = |pattern: &mut String| {
        if !pattern.ends_with('*') {
            pattern.push('*');
        }
    };
    match expression {
        Expression::Literal(Literal::String(string)) => match string.value {
            Some(value) => pattern.push_str(&String::from_utf8_lossy(value)),
            None => unknown(pattern),
        },
        Expression::CompositeString(CompositeString::Interpolated(string)) => {
            for part in string.parts.iter() {
                match part {
                    StringPart::Literal(literal) => match literal.value {
                        Some(value) => pattern.push_str(&String::from_utf8_lossy(value)),
                        None => pattern.push_str(&String::from_utf8_lossy(literal.raw)),
                    },
                    _ => unknown(pattern),
                }
            }
        }
        Expression::Binary(binary) if binary.operator.is_concatenation() => {
            push_name_parts(binary.lhs, pattern);
            push_name_parts(binary.rhs, pattern);
        }
        Expression::Parenthesized(inner) => push_name_parts(inner.expression, pattern),
        _ => unknown(pattern),
    }
}

/// The extension a class of `Drupal\<extension>\…` belongs to, other than
/// core's own `Drupal\Core` and `Drupal\Component`.
fn extension_of(fqn: &str) -> Option<&str> {
    let mut segments = fqn.trim_start_matches('\\').split('\\');
    let extension = (segments.next() == Some("Drupal")).then(|| segments.next())??;
    (!matches!(extension, "Core" | "Component") && segments.next().is_some()).then_some(extension)
}

/// Record the route name `new Url('…')` reads.
pub(crate) fn emit_drupal_url_spans(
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
    if crate::drupal::is_url_class(resolved) {
        emit_drupal_route_span(0, argument_list, ctx);
    }
}

/// Record the route name a call reads in its positional argument `index`,
/// or in the `route_name:` argument that names it, and the parameters of
/// that route it passes in the argument after it, or in the
/// `route_parameters:` argument.
pub(crate) fn emit_drupal_route_span(
    index: usize,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let Some(route) = argument_at(argument_list, index, b"route_name") else {
        return;
    };
    push_string_key_span(
        StringKeyKind::DrupalRoute,
        false,
        false,
        route,
        ctx.content,
        &mut ctx.spans,
    );
    let Some((route, _, _)) = resolved_string_literal(route, ctx.content) else {
        return;
    };
    let Some(parameters) = argument_at(argument_list, index + 1, b"route_parameters") else {
        return;
    };
    for (key, start, end) in parameter_keys(parameters, ctx.content) {
        ctx.spans.push(SymbolSpan {
            start,
            end,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::DrupalRouteParameter,
                key: crate::drupal::routing::route_parameter_key(route, key),
                is_write: false,
                is_optional: false,
            },
        });
    }
}

/// Record the route parameters a call on a typed receiver passes after the
/// route name it reads (see [`crate::drupal::route_parameter_call`]), for
/// the type engine to confirm against its receiver like the name.
pub(crate) fn record_drupal_route_parameter_sites(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal {
        return;
    }
    let Some((receiver, parameter)) = crate::drupal::route_parameter_call(member_name) else {
        return;
    };
    // The route name is read only when it is written first, as the
    // receiver's own sites read it.
    let Some(Argument::Positional(route)) = argument_list.arguments.first() else {
        return;
    };
    let Some((route, _, _)) = resolved_string_literal(route.value, ctx.content) else {
        return;
    };
    let Some(parameters) = argument_at(argument_list, 1, parameter.as_bytes()) else {
        return;
    };
    for (key, start, end) in parameter_keys(parameters, ctx.content) {
        ctx.typed_receiver_sites.push(TypedReceiverSite {
            start,
            end,
            key: crate::drupal::routing::route_parameter_key(route, key),
            is_write: false,
            is_optional: false,
            guards: 0,
            receiver,
        });
    }
}
