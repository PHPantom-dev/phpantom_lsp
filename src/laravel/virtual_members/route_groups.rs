//! The name and URI prefixes a route group applies: read off the options
//! array of `Route::group([...])` and off the fluent `Route::prefix()`,
//! `name()`/`as()` chain in front of `->group()`.

use mago_syntax::cst::*;

use super::const_eval::{Scope, const_string_prefix};
use crate::parser::{
    extract_string_literal, extract_string_literal_including_empty, first_string_arg,
    resolved_string_literal_including_empty,
};

/// The value a string-keyed option (e.g. `'as' => 'admin.'`) is set to in a
/// `Route::group([…], fn(){})` argument list.
///
/// The array may be in any position; all non-array arguments are skipped.
pub(crate) fn group_option_expression<'a>(
    args: impl Iterator<Item = &'a Expression<'a>>,
    content: &str,
    option: &str,
) -> Option<&'a Expression<'a>> {
    let mut found = None;
    for arg in args {
        let elements: Vec<&'a ArrayElement<'a>> = match arg {
            Expression::Array(arr) => arr.elements.iter().collect(),
            Expression::LegacyArray(arr) => arr.elements.iter().collect(),
            _ => continue,
        };
        for element in elements {
            let ArrayElement::KeyValue(kv) = element else {
                continue;
            };
            let Some((key, _, _)) = extract_string_literal(kv.key, content) else {
                continue;
            };
            if key == option {
                found = Some(kv.value);
            }
        }
    }
    found
}

/// Extract a string-keyed option (e.g. `'as' => 'admin.'`) from a
/// `Route::group([…], fn(){})` argument list.
fn extract_group_option_from_args<'a>(
    args: impl Iterator<Item = &'a Expression<'a>>,
    content: &str,
    option: &str,
) -> String {
    group_option_expression(args, content, option)
        .and_then(|value| extract_string_literal(value, content))
        .map(|(value, _, _)| value.to_string())
        .unwrap_or_default()
}

/// Extract the `'as' => 'prefix.'` name prefix from a `Route::group([…], fn(){})` argument list.
pub(crate) fn extract_as_prefix_from_args<'a>(
    args: impl Iterator<Item = &'a Expression<'a>>,
    content: &str,
) -> String {
    extract_group_option_from_args(args, content, "as")
}

/// The statically-known head of an `'as' => …` group name that is not a plain
/// string literal, as [`chain_dynamic_name_prefix`] gives for the fluent
/// spelling of the same group.
///
/// `None` when the array names no prefix, or names one that is fully known.
pub(crate) fn dynamic_as_prefix_from_args<'a>(
    args: impl Iterator<Item = &'a Expression<'a>>,
    content: &str,
    scope: &Scope,
) -> Option<String> {
    let value = group_option_expression(args, content, "as")?;
    if extract_string_literal(value, content).is_some() {
        return None;
    }
    Some(const_string_prefix(value, content, scope))
}

/// Extract the `'prefix' => 'admin'` URI prefix from a `Route::group([…], fn(){})`
/// argument list.
pub(crate) fn extract_uri_prefix_from_args<'a>(
    args: impl Iterator<Item = &'a Expression<'a>>,
    content: &str,
) -> String {
    extract_group_option_from_args(args, content, "prefix")
}

/// Join two URI segments the way Laravel's route prefixing does: both sides
/// lose their surrounding slashes and are joined with a single `/`.
///
/// An empty side is dropped, so `join_uri_segments("admin", "")` is `"admin"`.
pub(crate) fn join_uri_segments(left: &str, right: &str) -> String {
    let left = left.trim_matches('/');
    let right = right.trim_matches('/');
    if left.is_empty() {
        right.to_string()
    } else if right.is_empty() {
        left.to_string()
    } else {
        format!("{left}/{right}")
    }
}

/// The value a call chain sets for one group modifier.
///
/// Walking `Route::name('admin.')->middleware(…)` with `methods = [b"name"]`
/// yields `"admin."`; the same walk with `[b"prefix"]` recovers the URI prefix
/// of `Route::prefix('admin')->…`.  `RouteRegistrar::attribute()` overwrites
/// rather than appends, so when the chain sets the attribute more than once the
/// outermost link (applied last) wins: `Route::name('a.')->name('b.')` groups
/// under `b.`.  A link whose argument is not a string literal sets a value we
/// cannot read, which yields the empty string.
fn chain_modifier_value(expr: &Expression<'_>, content: &str, methods: &[&[u8]]) -> String {
    let matches = |ident: &[u8]| methods.iter().any(|m| ident.eq_ignore_ascii_case(m));
    let (ident, args, object) = match expr {
        Expression::Call(Call::Method(mc)) => (&mc.method, &mc.argument_list, Some(mc.object)),
        // Route::name('prefix.') — static entry point of the chain.
        Expression::Call(Call::StaticMethod(sc)) => (&sc.method, &sc.argument_list, None),
        _ => return String::new(),
    };
    if let ClassLikeMemberSelector::Identifier(ident) = ident
        && matches(ident.value)
    {
        return first_string_arg(args, content).unwrap_or("").to_string();
    }
    match object {
        Some(object) => chain_modifier_value(object, content, methods),
        None => String::new(),
    }
}

/// The route-name prefix set by the call chain that precedes `->group()`.
///
/// `RouteRegistrar` aliases `->name()` onto `->as()`, so either spelling sets
/// it, and both the instance links and the static entry point
/// (`Route::name('prefix.')`) are read.
pub(crate) fn chain_name_prefix<'a>(expr: &Expression<'a>, content: &str) -> String {
    chain_modifier_value(expr, content, &[b"name", b"as"])
}

/// The statically-known head of the name prefix a call chain sets, when the
/// `->name(…)` that sets it is not a plain string literal.
///
/// `Route::name('filament.' . $panelId . '.')->group(…)` yields
/// `Some("filament.")`: the group's full prefix is incomplete, so the names it
/// registers cannot be enumerated, but they all start with the part that was
/// written out.  `None` means the chain's name is a literal (or never set) and
/// [`chain_name_prefix`] has the whole of it.
pub(crate) fn chain_dynamic_name_prefix(
    expr: &Expression<'_>,
    content: &str,
    scope: &Scope,
) -> Option<String> {
    let (ident, args, object) = match expr {
        Expression::Call(Call::Method(mc)) => (&mc.method, &mc.argument_list, Some(mc.object)),
        Expression::Call(Call::StaticMethod(sc)) => (&sc.method, &sc.argument_list, None),
        _ => return None,
    };
    if let ClassLikeMemberSelector::Identifier(ident) = ident
        && (ident.value.eq_ignore_ascii_case(b"name") || ident.value.eq_ignore_ascii_case(b"as"))
    {
        if first_string_arg(args, content).is_some() {
            return None;
        }
        return args
            .arguments
            .iter()
            .next()
            .map(|argument| const_string_prefix(argument.value(), content, scope));
    }
    chain_dynamic_name_prefix(object?, content, scope)
}

/// The `->prefix('...')` URI segment set by the call chain that precedes
/// `->group()`.
pub(crate) fn chain_uri_prefix<'a>(expr: &Expression<'a>, content: &str) -> String {
    chain_modifier_value(expr, content, &[b"prefix"])
}

/// The `->uri('...')` value a Folio mount chain sets
/// (`Folio::path(...)->uri('admin')`).
pub(crate) fn chain_uri_modifier<'a>(expr: &Expression<'a>, content: &str) -> String {
    chain_modifier_value(expr, content, &[b"uri"])
}

/// The route-name prefix a chain sets ahead of a `resource()` registration.
///
/// `RouteRegistrar` aliases `->name()` onto `->as()`, so both spellings feed
/// the same attribute, and unlike the group modifiers they *replace* rather
/// than accumulate: `Route::as('a')->as('b')->resource(…)` names its routes
/// `b.photos.index`.  `None` means the chain never set one, which is not the
/// same as setting it to the empty string.
pub(crate) fn chain_as_prefix<'a>(expr: &Expression<'a>, content: &str) -> Option<String> {
    let is_as =
        |ident: &[u8]| ident.eq_ignore_ascii_case(b"as") || ident.eq_ignore_ascii_case(b"name");
    let prefix = |args: &ArgumentList<'_>| {
        extract_string_literal_including_empty(args.arguments.first()?.value(), content)
            .map(|(value, _, _)| value.to_string())
    };
    match expr {
        Expression::Call(Call::Method(mc)) => {
            let ClassLikeMemberSelector::Identifier(ident) = &mc.method else {
                return chain_as_prefix(mc.object, content);
            };
            // The outermost link is applied last, so it wins over anything
            // the rest of the chain set.
            if is_as(ident.value) {
                return prefix(&mc.argument_list);
            }
            chain_as_prefix(mc.object, content)
        }
        Expression::Call(Call::StaticMethod(sc)) => {
            let ClassLikeMemberSelector::Identifier(ident) = &sc.method else {
                return None;
            };
            is_as(ident.value)
                .then(|| prefix(&sc.argument_list))
                .flatten()
        }
        _ => None,
    }
}

// ── Registration verbs and action position ─────────────────────────────────

pub(crate) fn is_method_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_' || first >= 0x80)
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80)
}

/// Registration methods whose first argument is the route URI.
pub(crate) const URI_FIRST_ARG_METHODS: &[&[u8]] = &[
    b"get",
    b"post",
    b"put",
    b"patch",
    b"delete",
    b"options",
    b"any",
    b"view",
    b"redirect",
    b"permanentredirect",
];

/// Whether a router method registers a route (as opposed to modifying the
/// registrar or the route it returns).
pub(crate) fn is_registration_verb(method: &[u8]) -> bool {
    URI_FIRST_ARG_METHODS
        .iter()
        .chain([b"match".as_slice(), b"fallback".as_slice()].iter())
        .any(|verb| method.eq_ignore_ascii_case(verb))
}

/// Whether `method` registers a route on this receiver form. A
/// `RouteRegistrar` (a chain carrying attribute links) forwards the passthru
/// verbs and `match` but not `fallback`, which throws `BadMethodCallException`;
/// the router itself supports `fallback`.
pub(crate) fn is_registration_verb_for_receiver(method: &[u8], is_registrar: bool) -> bool {
    if is_registrar && method.eq_ignore_ascii_case(b"fallback") {
        return false;
    }
    is_registration_verb(method)
}

/// The argument a registration verb passes its action in, for a lower-cased
/// method name: `match` lists its verbs first, `fallback` has no URI, and
/// view/redirect registrations answer with something other than a controller
/// (`None`). The default covers the URI-first verbs. Pair the index with the
/// parameter name `action` through [`crate::call_args::argument_at`] so named
/// arguments bind whichever position they appear in.
pub(crate) fn action_argument_index(method: &[u8]) -> Option<usize> {
    match method {
        b"match" => Some(2),
        b"fallback" => Some(0),
        b"view" | b"redirect" | b"permanentredirect" => None,
        _ => Some(1),
    }
}

// ── Group namespaces on string actions ─────────────────────────────────────

/// The effective namespace of a route group. A group without a namespace
/// still counts as a parent when Laravel merges a nested group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NamespaceValue {
    /// The group sets no namespace of its own.
    Absent,
    /// A decoded literal namespace; a leading `\` resets the inherited one.
    Literal(String),
    /// Set to something that cannot be read statically.
    Unknowable,
}

/// Read the `'namespace' => …` option of a `Route::group([…], …)` argument
/// list: absent, a literal, or present but unreadable.
pub(crate) fn namespace_option_from_args(args: &ArgumentList<'_>, content: &str) -> NamespaceValue {
    match crate::call_args::argument_at(args, 0, b"attributes") {
        Some(attributes) => namespace_from_attributes(attributes, content),
        None => NamespaceValue::Absent,
    }
}

/// Read the `namespace` a group's attributes array sets. A non-array
/// attributes argument (a variable, say) is present but unreadable, so the
/// namespace is unknowable rather than absent. A `null` value is not `isset`
/// in PHP, so the group inherits its parent's namespace; a repeated key takes
/// the last value; the literal is decoded (`'App\\Sub'` → `App\Sub`).
fn namespace_from_attributes(expr: &Expression<'_>, content: &str) -> NamespaceValue {
    match route_option(expr, content, "namespace", None) {
        RouteOption::Absent
        | RouteOption::Value(Expression::Literal(literal::Literal::Null(_))) => {
            NamespaceValue::Absent
        }
        RouteOption::Unknown => NamespaceValue::Unknowable,
        RouteOption::Value(value) => namespace_literal(value, content),
    }
}

fn namespace_literal(expr: &Expression<'_>, content: &str) -> NamespaceValue {
    resolved_string_literal_including_empty(expr, content)
        .map_or(NamespaceValue::Unknowable, |(literal, _, _)| {
            NamespaceValue::Literal(literal.to_string())
        })
}

/// A spread or computed key may override an earlier option. An explicit
/// value after it settles that option again.
pub(crate) enum RouteOption<'a> {
    Absent,
    Unknown,
    Value(&'a Expression<'a>),
}

pub(crate) fn route_option<'a>(
    expr: &'a Expression<'a>,
    content: &str,
    key: &str,
    scope: Option<&Scope>,
) -> RouteOption<'a> {
    let elements = match crate::parser::unwrap_parens(expr) {
        Expression::Array(array) => array.elements.iter(),
        Expression::LegacyArray(array) => array.elements.iter(),
        _ => return RouteOption::Unknown,
    };
    let mut result = RouteOption::Absent;
    for element in elements {
        match element {
            ArrayElement::KeyValue(kv) => {
                match resolved_string_literal_including_empty(kv.key, content) {
                    Some((name, _, _)) if name == key => result = RouteOption::Value(kv.value),
                    Some(_) => {}
                    None => {
                        let empty = Scope::default();
                        match super::const_eval::const_string(
                            kv.key,
                            content,
                            scope.unwrap_or(&empty),
                        )
                        .as_deref()
                        {
                            Some(name) if name == key => result = RouteOption::Value(kv.value),
                            Some(_) => {}
                            None => result = RouteOption::Unknown,
                        }
                    }
                }
            }
            ArrayElement::Variadic(_) => result = RouteOption::Unknown,
            _ => {}
        }
    }
    result
}

/// Router accepts a list of callbacks or files, including lists with keys.
pub(crate) fn for_each_route_body<'a>(
    body: &'a Expression<'a>,
    mut visit: impl FnMut(&'a Expression<'a>),
) {
    let body = crate::parser::unwrap_parens(body);
    let elements = match body {
        Expression::Array(a) => a.elements.iter(),
        Expression::LegacyArray(a) => a.elements.iter(),
        _ => return visit(body),
    };
    for element in elements {
        match element {
            ArrayElement::Value(v) => visit(crate::parser::unwrap_parens(v.value)),
            ArrayElement::KeyValue(kv) => visit(crate::parser::unwrap_parens(kv.value)),
            _ => {}
        }
    }
}

pub(crate) fn group_callback<'a>(
    args: &'a ArgumentList<'a>,
    registrar: bool,
) -> Option<&'a Expression<'a>> {
    if registrar {
        crate::call_args::argument_at(args, 0, b"callback")
    } else {
        crate::call_args::argument_at(args, 1, b"routes")
    }
}

/// The `->namespace('…')` a registrar chain sets ahead of `->group()`.
///
/// `RouteRegistrar::attribute()` overwrites rather than appends, so the
/// outermost link wins; a link whose argument is not a string literal makes
/// the value unknowable. A chain that never sets one leaves it absent.
pub(crate) fn chain_namespace_prefix(expr: &Expression<'_>, content: &str) -> NamespaceValue {
    let (ident, args, object) = match expr {
        Expression::Call(Call::Method(mc)) => (&mc.method, &mc.argument_list, Some(mc.object)),
        Expression::Call(Call::StaticMethod(sc)) => (&sc.method, &sc.argument_list, None),
        Expression::Parenthesized(p) => return chain_namespace_prefix(p.expression, content),
        _ => return NamespaceValue::Absent,
    };
    if let ClassLikeMemberSelector::Identifier(ident) = ident
        && ident.value.eq_ignore_ascii_case(b"namespace")
    {
        return crate::call_args::argument_at(args, 0, b"namespace")
            .map_or(NamespaceValue::Unknowable, |expr| {
                namespace_literal(expr, content)
            });
    }
    match object {
        Some(object) => chain_namespace_prefix(object, content),
        None => NamespaceValue::Absent,
    }
}

/// Only nested groups go through Laravel's RouteGroup::formatNamespace.
/// A leading backslash resets even an unknown parent.
pub(crate) fn merge_namespace(
    parent: Option<&NamespaceValue>,
    own: NamespaceValue,
) -> NamespaceValue {
    use NamespaceValue::*;
    match (parent, own) {
        (None, own) => own,
        (Some(parent), Absent) => parent.clone(),
        (_, Unknowable) => Unknowable,
        (Some(parent), Literal(value)) => {
            let trimmed = value.trim_matches('\\');
            if value.starts_with('\\') {
                return Literal(trimmed.to_owned());
            }
            match parent {
                Absent => Literal(trimmed.to_owned()),
                Literal(prefix) => Literal(format!("{}\\{trimmed}", prefix.trim_matches('\\'))),
                Unknowable => Unknowable,
            }
        }
    }
}

/// Router::prependGroupNamespace checks the prefix as written, without
/// requiring a trailing separator. Absolute controller names bypass it.
pub(crate) fn prefix_class(class: &str, namespace: Option<&NamespaceValue>) -> Option<String> {
    if let Some(absolute) = class.strip_prefix('\\') {
        return (!absolute.is_empty()).then(|| absolute.to_owned());
    }
    if class.is_empty() {
        return None;
    }
    match namespace {
        Some(NamespaceValue::Unknowable) => None,
        Some(NamespaceValue::Literal(prefix)) if !class.starts_with(prefix) => {
            Some(format!("{}\\{class}", prefix.trim_start_matches('\\')))
        }
        _ => Some(class.to_owned()),
    }
}

/// Registrar attributes and the fluent helpers from Laravel's
/// `CreatesRegularExpressionRouteConstraints` trait.
const REGISTRAR_ATTRIBUTES: &[&[u8]] = &[
    b"as",
    b"can",
    b"controller",
    b"domain",
    b"metadata",
    b"middleware",
    b"missing",
    b"name",
    b"namespace",
    b"prefix",
    b"scopebindings",
    b"where",
    b"wherealpha",
    b"wherealphanumeric",
    b"wherein",
    b"wherenumber",
    b"whereulid",
    b"whereuuid",
    b"withoutmiddleware",
    b"withoutscopedbindings",
];

/// The name and body of a router macro defined in the route source itself.
pub(crate) fn router_macro<'a>(
    args: &'a ArgumentList<'a>,
    content: &str,
) -> Option<(&'a str, &'a Expression<'a>)> {
    use crate::call_args::argument_at;
    let (name, _, _) =
        crate::parser::resolved_string_literal(argument_at(args, 0, b"name")?, content)?;
    let body = crate::parser::unwrap_parens(argument_at(args, 1, b"macro")?);
    matches!(body, Expression::Closure(_) | Expression::ArrowFunction(_)).then_some((name, body))
}

/// A registration can follow a registrar attribute or Router::group().
/// Stop at calls that return a Route, a controller or another service.
///
/// The root returned is the facade class of a static call or the receiver
/// expression the chain starts from: a variable, or a container lookup
/// (`app('router')`, `$app->make(Router::class)`). The caller decides
/// whether it holds the router.
pub(crate) fn router_receiver<'a>(
    mut expr: &'a Expression<'a>,
) -> Option<(&'a Expression<'a>, bool)> {
    let mut registrar = false;
    loop {
        let (method, receiver, is_static) = match expr {
            Expression::Call(Call::Method(mc)) => (&mc.method, mc.object, false),
            Expression::Call(Call::StaticMethod(sc)) => (&sc.method, sc.class, true),
            Expression::Parenthesized(p) => {
                expr = p.expression;
                continue;
            }
            _ => return Some((expr, registrar)),
        };
        let ClassLikeMemberSelector::Identifier(ident) = method else {
            return None;
        };
        let name = ident.value;
        if REGISTRAR_ATTRIBUTES
            .iter()
            .any(|attr| name.eq_ignore_ascii_case(attr))
        {
            registrar = true;
        } else if !is_static
            && (name.eq_ignore_ascii_case(b"make") || name.eq_ignore_ascii_case(b"makeWith"))
        {
            return Some((expr, registrar));
        } else if !name.eq_ignore_ascii_case(b"group") {
            return None;
        }
        if is_static {
            return Some((receiver, registrar));
        }
        expr = receiver;
    }
}
