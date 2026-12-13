use mago_span::HasSpan;
use mago_syntax::cst::*;

use super::is_route_attribute;
use crate::atom::bytes_to_str;
use crate::parser::resolved_string_literal;
use crate::symbol_map::docblock::get_docblock_text_with_offset;
use crate::symbol_map::extraction::{ExtractionCtx, bare_variable_name};
use crate::symbol_map::{SYMFONY_ROUTING_CONFIGURATOR, StringKeyKind, SymbolKind, SymbolSpan};
use crate::symfony::facts::RouteImport;

/// The classes an older application's `@Route` docblock annotation is
/// imported from.
const ROUTE_ANNOTATIONS: [&str; 2] = [
    "Symfony\\Component\\Routing\\Annotation\\Route",
    "Sensio\\Bundle\\FrameworkExtraBundle\\Configuration\\Route",
];

/// Note a parameter typed as Symfony's routing configurator, whose
/// `import()` loads routes from elsewhere: the one a routing configuration
/// file's closure takes, or a kernel's `configureRoutes()`.  The kernel's
/// container configurator has an `import()` of its own, so the receiver of
/// one is what tells the two apart.
pub(crate) fn note_routing_configurator_parameter(
    param: &FunctionLikeParameter<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.symfony {
        return;
    }
    let Some(Hint::Identifier(hint)) = &param.hint else {
        return;
    };
    let resolved = ctx
        .resolved_name_at(hint.span().start.offset)
        .unwrap_or_else(|| bytes_to_str(hint.value()));
    if resolved
        .trim_start_matches('\\')
        .eq_ignore_ascii_case(SYMFONY_ROUTING_CONFIGURATOR)
    {
        ctx.symfony_state
            .routing_configurator_params
            .push(bare_variable_name(param.variable.name));
    }
}

/// Track what a variable assigned a routing configurator's collection
/// prefixes the routes added on it with.
pub(crate) fn note_route_configurator_assignment(
    assign: &Assignment<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    // Only a file that takes a routing configurator builds routes on one.
    if ctx.symfony_state.routing_configurator_params.is_empty() || !assign.operator.is_assign() {
        return;
    }
    let Expression::Variable(Variable::Direct(variable)) = assign.lhs else {
        return;
    };
    let name = bytes_to_str(variable.name);
    let name = name.strip_prefix('$').unwrap_or(name);
    let prefix = match assign.rhs {
        Expression::Call(Call::Method(_))
        | Expression::Variable(_)
        | Expression::Parenthesized(_) => Some(symfony_route_name_prefix(assign.rhs, ctx)),
        _ => None,
    };
    ctx.symfony_state
        .route_prefix_vars
        .retain(|(tracked, _)| tracked != name);
    // A configurator without a prefix is what an untracked variable reads
    // as anyway.
    if let Some(prefix) = prefix.filter(|prefix| prefix.as_deref() != Some("")) {
        ctx.symfony_state
            .route_prefix_vars
            .push((name.to_string(), prefix));
    }
}

/// The name prefix the routes added on the routing configurator `receiver`
/// take: the names of the `collection()` calls along its chain, after the
/// prefix of the variable it starts from.  `None` when one of them is not a
/// literal.
pub(crate) fn symfony_route_name_prefix(
    receiver: &Expression<'_>,
    ctx: &ExtractionCtx<'_>,
) -> Option<String> {
    let mut segments = Vec::new();
    let mut link = receiver;
    let root = loop {
        match link {
            Expression::Call(Call::Method(call)) => {
                if let ClassLikeMemberSelector::Identifier(method) = &call.method
                    && method.value.eq_ignore_ascii_case(b"collection")
                    && let Some(argument) = call.argument_list.arguments.first()
                {
                    let (name, _, _) = resolved_string_literal(argument.value(), ctx.content)?;
                    segments.push(name);
                }
                link = call.object;
            }
            Expression::Parenthesized(inner) => link = inner.expression,
            other => break other,
        }
    };
    let mut prefix = match root {
        Expression::Variable(Variable::Direct(variable)) => {
            let name = bytes_to_str(variable.name);
            let name = name.strip_prefix('$').unwrap_or(name);
            ctx.symfony_state
                .route_prefix_vars
                .iter()
                .rev()
                .find(|(tracked, _)| tracked == name)
                .map_or(Some(String::new()), |(_, prefix)| prefix.clone())?
        }
        _ => String::new(),
    };
    for segment in segments.iter().rev() {
        prefix.push_str(segment);
    }
    Some(prefix)
}

/// Record that the file declares routes under `name_prefix` whose names
/// cannot be read.
pub(crate) fn record_symfony_unreadable_routes(name_prefix: String, ctx: &mut ExtractionCtx<'_>) {
    let import = RouteImport {
        resource: None,
        loader: None,
        name_prefix,
    };
    if !ctx
        .symfony_state
        .route_imports
        .iter()
        .any(|(_, known)| *known == import)
    {
        // No `import()` call starts at offset 0, so no `namePrefix()`
        // finds this one.
        ctx.symfony_state.route_imports.push((0, import));
    }
}

/// Record the routes a routing configurator's `import()` loads.
pub(super) fn record_route_import(
    object: &Expression<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let Expression::Variable(Variable::Direct(variable)) = object else {
        return;
    };
    let name = bytes_to_str(variable.name);
    let name = name.strip_prefix('$').unwrap_or(name);
    if !ctx
        .symfony_state
        .routing_configurator_params
        .iter()
        .any(|param| param == name)
    {
        return;
    }
    let mut resource = None;
    let mut loader = None;
    for (index, argument) in argument_list.arguments.iter().enumerate() {
        let parameter = match argument {
            Argument::Named(named) => bytes_to_str(named.name.value),
            Argument::Positional(_) if index == 0 => "resource",
            Argument::Positional(_) if index == 1 => "type",
            Argument::Positional(_) => continue,
        };
        match parameter {
            "resource" => resource = import_resource(argument.value(), ctx.content),
            "type" => {
                loader = resolved_string_literal(argument.value(), ctx.content)
                    .map(|(loader, _, _)| loader.to_string());
            }
            _ => {}
        }
    }
    ctx.symfony_state.route_imports.push((
        argument_list.span().start.offset,
        RouteImport {
            resource,
            loader,
            name_prefix: String::new(),
        },
    ));
}

/// What an `import()` loads: a literal, or a path built from `__DIR__`,
/// which is the importing file's own directory and so reads as relative to
/// it.
fn import_resource(value: &Expression<'_>, content: &str) -> Option<String> {
    if let Some((resource, _, _)) = resolved_string_literal(value, content) {
        return Some(resource.to_string());
    }
    crate::document_links::try_evaluate_path_expr(value, std::path::Path::new("."))
}

/// Put a `namePrefix()` in front of the names of the routes the `import()`
/// it is chained to loads.
pub(super) fn record_route_name_prefix(
    object: &Expression<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if ctx.symfony_state.routing_configurator_params.is_empty() {
        return;
    }
    let prefix = argument_list
        .arguments
        .first()
        .and_then(|argument| resolved_string_literal(argument.value(), ctx.content))
        .map(|(prefix, _, _)| prefix.to_string());
    let mut link = object;
    let import = loop {
        match link {
            Expression::Call(Call::Method(call)) => {
                if let ClassLikeMemberSelector::Identifier(method) = &call.method
                    && method.value.eq_ignore_ascii_case(b"import")
                {
                    break Some(call.argument_list.span().start.offset);
                }
                link = call.object;
            }
            Expression::Parenthesized(inner) => link = inner.expression,
            _ => break None,
        }
    };
    let import = import.and_then(|offset| {
        ctx.symfony_state
            .route_imports
            .iter_mut()
            .find(|(start, _)| *start == offset)
            .map(|(_, import)| import)
    });
    match (import, prefix) {
        // A later prefix goes in front of an earlier one.
        (Some(import), Some(prefix)) => import.name_prefix.insert_str(0, &prefix),
        (Some(import), None) => {
            import.resource = None;
            import.name_prefix.clear();
        }
        // Imported somewhere this cannot follow, so whichever routes it
        // renames are unknown.
        (None, _) => record_symfony_unreadable_routes(String::new(), ctx),
    }
}

/// A route's name, as its declaration writes it.
pub(crate) enum RouteName {
    /// No name: Symfony derives one from the class and the method.
    Absent,
    /// A literal, with the byte range of its text.
    Literal(String, usize, usize),
    /// Something other than a literal, such as a constant.
    Unreadable,
}

/// One `#[Route]` attribute or `@Route` annotation, by what bears on the
/// names it declares.
pub(crate) struct RouteDeclaration {
    pub(crate) name: RouteName,
    /// The byte range a derived name spans: the path, or the whole
    /// declaration when the path is not a literal.
    at: (usize, usize),
    /// The aliases, each with the byte range of its text.
    aliases: Vec<(String, usize, usize)>,
    /// The locales of a localized path (`path: ['en' => …, 'nl' => …]`),
    /// in order.  Empty for a path that is one string.
    locales: Vec<String>,
}

/// The locales a localized path (`['en' => '/contact', …]`) is keyed by.
fn route_locales(value: &Expression<'_>, content: &str) -> Vec<String> {
    let Expression::Array(array) = value else {
        return Vec::new();
    };
    array
        .elements
        .iter()
        .filter_map(|element| match element {
            ArrayElement::KeyValue(entry) => resolved_string_literal(entry.key, content),
            _ => None,
        })
        .map(|(locale, _, _)| locale.to_string())
        .collect()
}

/// The name a `#[Route]`'s `name:` gives: a literal, or a constant of
/// `class` itself (`self::ROUTE`) whose value is one, with the byte range of
/// the literal's text or of the whole access.
fn route_name_value(
    value: &Expression<'_>,
    class: &Class<'_>,
    ctx: &ExtractionCtx<'_>,
) -> Option<(String, usize, usize)> {
    if let Some((name, start, end)) = resolved_string_literal(value, ctx.content) {
        return Some((name.to_string(), start, end));
    }
    let Expression::Access(Access::ClassConstant(access)) = value else {
        return None;
    };
    let ClassLikeConstantSelector::Identifier(constant) = &access.constant else {
        return None;
    };
    let names_class = match access.class {
        Expression::Self_(_) | Expression::Static(_) => true,
        Expression::Identifier(identifier) => {
            let own = ctx.resolved_name_at(class.name.span.start.offset);
            let named = ctx.resolved_name_at(identifier.span().start.offset);
            own.zip(named).is_some_and(|(own, named)| {
                own.trim_start_matches('\\')
                    .eq_ignore_ascii_case(named.trim_start_matches('\\'))
            })
        }
        _ => false,
    };
    if !names_class {
        return None;
    }
    let item = class.members.iter().find_map(|member| {
        let ClassLikeMember::Constant(declaration) = member else {
            return None;
        };
        declaration
            .items
            .iter()
            .find(|item| item.name.value == constant.value)
    })?;
    let (name, _, _) = resolved_string_literal(item.value, ctx.content)?;
    // The whole access, since the constant's own name is a member access
    // span already, and of two spans over the same text only one is kept.
    let span = access.span();
    Some((
        name.to_string(),
        span.start.offset as usize,
        span.end.offset as usize,
    ))
}

/// The routes the `#[Route]` attributes in `attribute_lists` declare, and
/// the `@Route` annotations in `docblock` (its text and offset), on `class`
/// or one of its methods.
pub(crate) fn route_declarations(
    attribute_lists: &Sequence<'_, AttributeList<'_>>,
    docblock: Option<(&str, u32)>,
    class: &Class<'_>,
    ctx: &ExtractionCtx<'_>,
) -> Vec<RouteDeclaration> {
    let mut routes = Vec::new();
    for attribute in attribute_lists
        .iter()
        .flat_map(|list| list.attributes.iter())
    {
        let written = bytes_to_str(attribute.name.value());
        let name_span = attribute.name.span();
        let resolved = ctx
            .resolved_name_at(name_span.start.offset)
            .unwrap_or(written);
        if !is_route_attribute(resolved) {
            continue;
        }
        // The whole attribute: its class name is a span already.
        let attribute_span = attribute.span();
        let mut route = RouteDeclaration {
            name: RouteName::Absent,
            at: (
                attribute_span.start.offset as usize,
                attribute_span.end.offset as usize,
            ),
            aliases: Vec::new(),
            locales: Vec::new(),
        };
        if let Some(arguments) = &attribute.argument_list {
            for (index, argument) in arguments.arguments.iter().enumerate() {
                let (parameter, value) = match argument {
                    PartialArgument::Named(named) => (bytes_to_str(named.name.value), named.value),
                    PartialArgument::Positional(positional) if index == 0 => {
                        ("path", positional.value)
                    }
                    PartialArgument::Positional(positional) if index == 1 => {
                        ("name", positional.value)
                    }
                    _ => continue,
                };
                match parameter {
                    "path" => {
                        if let Some((_, start, end)) = resolved_string_literal(value, ctx.content) {
                            route.at = (start, end);
                        }
                        route.locales = route_locales(value, ctx.content);
                    }
                    "name" => {
                        route.name = match route_name_value(value, class, ctx) {
                            Some((name, start, end)) => RouteName::Literal(name, start, end),
                            None if matches!(value, Expression::Literal(Literal::Null(_))) => {
                                RouteName::Absent
                            }
                            None => RouteName::Unreadable,
                        };
                    }
                    "alias" => route.aliases = route_aliases(value, ctx.content),
                    _ => {}
                }
            }
        }
        routes.push(route);
    }
    if let Some((text, offset)) = docblock {
        routes.extend(annotation_routes(text, offset as usize));
    }
    routes
}

/// The aliases a `#[Route]`'s `alias:` declares: one name, or a list.
fn route_aliases(value: &Expression<'_>, content: &str) -> Vec<(String, usize, usize)> {
    let values: Vec<&Expression<'_>> = match value {
        Expression::Array(array) => array
            .elements
            .iter()
            .filter_map(|element| match element {
                ArrayElement::Value(value) => Some(value.value),
                _ => None,
            })
            .collect(),
        alias => vec![alias],
    };
    values
        .into_iter()
        .filter_map(|alias| resolved_string_literal(alias, content))
        .map(|(alias, start, end)| (alias.to_string(), start, end))
        .collect()
}

/// Whether the file imports the class of the `@Route` annotation, without
/// which a docblock's `@Route` is something else.
fn uses_route_annotations(ctx: &mut ExtractionCtx<'_>) -> bool {
    let content = ctx.content;
    *ctx.symfony_state
        .uses_route_annotations
        .get_or_insert_with(|| {
            ROUTE_ANNOTATIONS
                .iter()
                .any(|annotation| content.contains(annotation))
        })
}

/// The docblock of the declaration at `span`, and where it starts.
fn route_docblock<'a>(span: mago_span::Span, ctx: &ExtractionCtx<'a>) -> Option<(&'a str, u32)> {
    get_docblock_text_with_offset(ctx.trivias, ctx.content, &span)
}

/// What one argument of an annotation is: a string, by the byte range of
/// its text, a map (`{"en": "/contact", …}`), by its keys, or anything else.
enum AnnotationValue {
    Str(usize, usize),
    Map(Vec<String>),
    Other,
}

/// Where the next argument of an annotation starts, from `pos`: past the
/// whitespace and the `*` that continues a docblock line.
fn skip_annotation_blank(doc: &[u8], mut pos: usize) -> usize {
    while doc
        .get(pos)
        .is_some_and(|byte| byte.is_ascii_whitespace() || *byte == b'*')
    {
        pos += 1;
    }
    pos
}

/// The annotation value starting at `pos`, and where it ends.
fn annotation_value(doc: &[u8], pos: usize) -> (AnnotationValue, usize) {
    let mut pos = skip_annotation_blank(doc, pos);
    if doc.get(pos) == Some(&b'"') {
        return match memchr::memchr(b'"', &doc[pos + 1..]) {
            Some(len) => (AnnotationValue::Str(pos + 1, pos + 1 + len), pos + len + 2),
            None => (AnnotationValue::Other, doc.len()),
        };
    }
    if doc.get(pos) == Some(&b'{') {
        return annotation_map(doc, pos);
    }
    let mut depth = 0usize;
    while let Some(&byte) = doc.get(pos) {
        match byte {
            b'"' => {
                pos = memchr::memchr(b'"', &doc[pos + 1..]).map_or(doc.len(), |len| pos + len + 1);
            }
            b'{' | b'(' => depth += 1,
            b'}' | b')' if depth > 0 => depth -= 1,
            b')' | b',' => break,
            _ => {}
        }
        pos += 1;
    }
    (AnnotationValue::Other, pos)
}

/// The annotation map or list whose `{` is at `pos`, by the keys of its
/// entries (`"en": …`, `"en" = …`, or `en = …`), and where it ends.  A list
/// has no keys.
fn annotation_map(doc: &[u8], mut pos: usize) -> (AnnotationValue, usize) {
    let mut keys = Vec::new();
    let mut depth = 0usize;
    // Whether the entry of the map itself that starts next can be a key.
    let mut at_entry = false;
    while let Some(&byte) = doc.get(pos) {
        let key = match byte {
            b'"' => {
                let Some(len) = memchr::memchr(b'"', &doc[pos + 1..]) else {
                    break;
                };
                let key = (pos + 1, pos + 1 + len);
                pos += len + 2;
                Some(key)
            }
            b'_' | b'a'..=b'z' | b'A'..=b'Z' => {
                let start = pos;
                pos += doc[pos..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
                    .count();
                Some((start, pos))
            }
            _ => None,
        };
        if let Some((start, end)) = key {
            let after = skip_annotation_blank(doc, pos);
            if depth == 1 && at_entry && matches!(doc.get(after), Some(b':' | b'=')) {
                // Cut at a quote or an ASCII name, so always UTF-8.
                if let Ok(key) = std::str::from_utf8(&doc[start..end]) {
                    keys.push(key.to_string());
                }
            }
            at_entry = false;
            continue;
        }
        match byte {
            b'{' | b'(' => {
                depth += 1;
                at_entry = depth == 1;
            }
            b'}' | b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return (AnnotationValue::Map(keys), pos + 1);
                }
            }
            b',' if depth == 1 => at_entry = true,
            byte if byte.is_ascii_whitespace() || byte == b'*' => {}
            _ => at_entry = false,
        }
        pos += 1;
    }
    (AnnotationValue::Map(keys), doc.len())
}

/// The `@Route(…)` annotations of a docblock that starts at `offset`.
fn annotation_routes(doc: &str, offset: usize) -> Vec<RouteDeclaration> {
    const TAG: &str = "@Route";
    let bytes = doc.as_bytes();
    let mut routes = Vec::new();
    let mut cursor = 0;
    while let Some(found) = doc[cursor..].find(TAG) {
        let tag = cursor + found;
        cursor = tag + TAG.len();
        let mut pos = skip_annotation_blank(bytes, cursor);
        if bytes.get(pos) != Some(&b'(') {
            continue;
        }
        pos += 1;
        let mut route = RouteDeclaration {
            name: RouteName::Absent,
            at: (offset + tag, offset + cursor),
            aliases: Vec::new(),
            locales: Vec::new(),
        };
        let mut index = 0;
        loop {
            pos = skip_annotation_blank(bytes, pos);
            match bytes.get(pos) {
                None => break,
                Some(b')') => {
                    pos += 1;
                    break;
                }
                Some(b',') => {
                    index += 1;
                    pos += 1;
                    continue;
                }
                Some(_) => {}
            }
            // `name="…"`, `name: "…"`, or a positional value.
            let ident_end = pos
                + bytes[pos..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
                    .count();
            let after = skip_annotation_blank(bytes, ident_end);
            let parameter = if ident_end > pos && matches!(bytes.get(after), Some(b'=' | b':')) {
                let parameter = &doc[pos..ident_end];
                pos = after + 1;
                parameter
            } else if index == 0 {
                "path"
            } else {
                ""
            };
            let (value, next) = annotation_value(bytes, pos);
            pos = next;
            match (parameter, value) {
                ("path" | "value", AnnotationValue::Str(start, end)) => {
                    route.at = (offset + start, offset + end);
                }
                ("path" | "value", AnnotationValue::Map(locales)) => route.locales = locales,
                ("name", AnnotationValue::Str(start, end)) => {
                    route.name = RouteName::Literal(
                        doc[start..end].to_string(),
                        offset + start,
                        offset + end,
                    );
                }
                ("name", AnnotationValue::Other) => route.name = RouteName::Unreadable,
                _ => {}
            }
        }
        cursor = cursor.max(pos);
        routes.push(route);
    }
    routes
}

/// Emit the route names a class's `#[Route]` attributes and `@Route`
/// annotations declare.
///
/// A route on a method is named by its `name:`, after the name of the
/// class's own first route, which prefixes every route in it.  A route with
/// no name is given the one Symfony derives from the class and the method,
/// spanning its path.  A class with no routes on its methods and an
/// `__invoke()` is a single action, and its own routes are its routes.  An
/// alias is declared as it is written, without the prefix.  A name that is
/// not a literal is recorded as one that cannot be read.
///
/// Symfony names a route more ways than its declaration writes.  A
/// localized path (`['en' => '/contact', …]`, on the route or the class's
/// prefix) adds a route per locale, `contact.en`; the base name still
/// generates the current locale's.  An action with exactly one route also
/// answers to `App\Controller\Foo::bar`, and a class whose only route is
/// its `__invoke()` to `App\Controller\Foo` and `App\Controller\Foo::__invoke`.
pub(super) fn emit_symfony_route_spans(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.symfony {
        return;
    }
    let annotations = uses_route_annotations(ctx);
    let class_doc = if annotations {
        route_docblock(class.span(), ctx)
    } else {
        None
    };
    let class_routes = route_declarations(&class.attribute_lists, class_doc, class, ctx);
    // Derived names are spelled from the class an action is loaded with,
    // which an abstract one never is.
    let derive = (!class.modifiers.contains_abstract())
        .then(|| ctx.resolved_name_at(class.name.span.start.offset))
        .flatten()
        .map(|class| class.trim_start_matches('\\'));
    let mut spans = Vec::new();

    let prefix = match class_routes.first().map(|route| &route.name) {
        Some(RouteName::Literal(name, _, _)) => name.as_str(),
        // Every route in the class takes a prefix that cannot be read.
        Some(RouteName::Unreadable) => {
            record_symfony_unreadable_routes(String::new(), ctx);
            return;
        }
        _ => "",
    };
    let class_locales: &[String] = class_routes
        .first()
        .map_or(&[], |route| route.locales.as_slice());
    let mut any_method_route = false;
    let mut unreadable = false;
    let mut invoke = None;
    // The routes the class adds, and where the last one is declared.
    let mut count = 0;
    let mut last_at = (0, 0);
    let mut routes_invoke = false;
    for member in class.members.iter() {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        let method_name = bytes_to_str(method.name.value);
        let is_invoke = method_name.eq_ignore_ascii_case("__invoke");
        if is_invoke {
            invoke = Some(method_name);
        }
        let method_doc = if annotations {
            route_docblock(method.span(), ctx)
        } else {
            None
        };
        let routes = route_declarations(&method.attribute_lists, method_doc, class, ctx);
        if routes.is_empty() {
            continue;
        }
        any_method_route = true;
        routes_invoke |= is_invoke;
        let action = push_action_route_spans(
            &routes,
            prefix,
            class_locales,
            derive,
            method_name,
            &mut spans,
        );
        unreadable |= action.unreadable;
        if action.count == 1
            && let Some(class) = derive
        {
            declare_route(
                &mut spans,
                StringKeyKind::SymfonyRoute,
                format!("{class}::{method_name}"),
                action.at,
            );
        }
        count += action.count;
        last_at = action.at;
    }
    if unreadable {
        record_symfony_unreadable_routes(prefix.to_string(), ctx);
    }
    if !any_method_route
        && let Some(invoke) = invoke
        && !class_routes.is_empty()
    {
        let action = push_action_route_spans(&class_routes, "", &[], derive, invoke, &mut spans);
        if action.unreadable {
            record_symfony_unreadable_routes(String::new(), ctx);
        }
        routes_invoke = true;
        count = action.count;
        last_at = action.at;
    }
    if routes_invoke
        && count == 1
        && let Some(class) = derive
    {
        declare_route(
            &mut spans,
            StringKeyKind::SymfonyRoute,
            class.to_string(),
            last_at,
        );
        declare_route(
            &mut spans,
            StringKeyKind::SymfonyRoute,
            format!("{class}::__invoke"),
            last_at,
        );
    }
    ctx.spans.extend(spans);
}

/// Declare the route `key`, a `kind` key, over the byte range `at`.
fn declare_route(
    spans: &mut Vec<SymbolSpan>,
    kind: StringKeyKind,
    key: String,
    at: (usize, usize),
) {
    spans.push(SymbolSpan {
        start: at.0 as u32,
        end: at.1 as u32,
        kind: SymbolKind::StringKey {
            kind,
            key,
            is_write: true,
            is_optional: false,
        },
    });
}

/// What the routes of one action add.
struct ActionRoutes {
    /// Whether one of them has a name that cannot be read.
    unreadable: bool,
    /// How many routes they add: one per locale of a localized path.
    count: usize,
    /// Where the last of them is declared.
    at: (usize, usize),
}

/// The spans the routes of one action declare.  `derive_from` is the class
/// to derive a name from for a route that has none; Symfony numbers the
/// unnamed routes of one action from the second one on.  A route whose own
/// path is not localized takes the locales of the class's prefix,
/// `class_locales`.
fn push_action_route_spans(
    routes: &[RouteDeclaration],
    prefix: &str,
    class_locales: &[String],
    derive_from: Option<&str>,
    method: &str,
    spans: &mut Vec<SymbolSpan>,
) -> ActionRoutes {
    let mut unnamed = 0;
    let mut action = ActionRoutes {
        unreadable: false,
        count: 0,
        at: (0, 0),
    };
    for route in routes {
        let derived = match (&route.name, derive_from) {
            (RouteName::Absent, Some(class)) => {
                unnamed += 1;
                Some(default_route_name(class, method, unnamed - 1))
            }
            _ => None,
        };
        let locales = if route.locales.is_empty() {
            class_locales
        } else {
            &route.locales
        };
        action.unreadable |= push_route_spans(
            route,
            prefix,
            derived,
            StringKeyKind::SymfonyRoute,
            locales,
            spans,
        );
        action.count += locales.len().max(1);
        action.at = route.at;
    }
    action
}

/// The spans one route declares as `kind` keys: its name, or the `derived`
/// one, and its aliases, each under every one of its `locales`.  A localized route's own
/// name still generates the current locale's route; an alias's does not.
/// Whether its name cannot be read.
pub(crate) fn push_route_spans(
    route: &RouteDeclaration,
    prefix: &str,
    derived: Option<String>,
    kind: StringKeyKind,
    locales: &[String],
    spans: &mut Vec<SymbolSpan>,
) -> bool {
    let localized = |spans: &mut Vec<SymbolSpan>, name: &str, at: (usize, usize)| {
        for locale in locales {
            declare_route(spans, kind, format!("{name}.{locale}"), at);
        }
    };
    let declare = |spans: &mut Vec<SymbolSpan>, name: String, at: (usize, usize)| {
        localized(spans, &name, at);
        declare_route(spans, kind, name, at);
    };
    let unreadable = match &route.name {
        RouteName::Literal(name, start, end) => {
            declare(spans, format!("{prefix}{name}"), (*start, *end));
            false
        }
        RouteName::Absent => {
            if let Some(derived) = derived {
                declare(spans, format!("{prefix}{derived}"), route.at);
            }
            false
        }
        RouteName::Unreadable => true,
    };
    for (alias, start, end) in &route.aliases {
        if locales.is_empty() {
            declare_route(spans, kind, alias.clone(), (*start, *end));
        } else {
            localized(spans, alias, (*start, *end));
        }
    }
    unreadable
}

/// The name Symfony's framework gives a route declared without one: the
/// class and the method, lowercased and joined with `_`, with `Controller`
/// and `Bundle` dropped from the namespace segments and an `Action` suffix
/// dropped from the method.  The `index`th unnamed route of one method
/// takes `_index` after it.
pub(super) fn default_route_name(class: &str, method: &str, index: usize) -> String {
    let mut name = format!("{}_{method}", class.trim_start_matches('\\')).replace('\\', "_");
    name.make_ascii_lowercase();
    if index > 0 {
        name.push_str(&format!("_{index}"));
    }
    let mut name = name.replace("bundle_", "_").replace("controller_", "_");
    if method.ends_with("Action") || method.ends_with("_action") {
        let digits = name.len() - name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let suffix_start = if digits > 0 && name[..name.len() - digits].ends_with('_') {
            name.len() - digits - 1
        } else {
            name.len()
        };
        if name[..suffix_start].ends_with("action") {
            name.replace_range(suffix_start - "action".len()..suffix_start, "");
        }
    }
    name.replace("__", "_")
}
