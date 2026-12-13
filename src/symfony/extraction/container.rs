use mago_span::HasSpan;
use mago_syntax::cst::*;

use super::routes::record_symfony_unreadable_routes;
use super::{CONFIGURATOR_NS, uses_symfony_configurators};
use crate::atom::bytes_to_str;
use crate::parser::resolved_string_literal;
use crate::symbol_map::extraction::{ExtractionCtx, literal_name_prefix};
use crate::symbol_map::{ReceiverClass, StringKeyKind, SymbolKind, SymbolSpan, TypedReceiverSite};
use crate::symfony::facts::{ContainerValue, ContainerValueSite, ServiceDecoration};

const DEFINITION: &str = "Symfony\\Component\\DependencyInjection\\Definition";
const CHILD_DEFINITION: &str = "Symfony\\Component\\DependencyInjection\\ChildDefinition";

/// The kernel class an application's kernel extends.
const KERNEL: &str = "Symfony\\Component\\HttpKernel\\Kernel";

/// What an application's kernel says about the names the project has,
/// beyond what it declares outright.
///
/// A kernel that overrides `loadRoutes()` loads routes some other way than
/// the routing files read (see [`crate::symfony::route_world`]), and the
/// parameters a kernel's `getKernelParameters()` adds are declared there.
pub(super) fn note_symfony_kernel_class(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.symfony {
        return;
    }
    let is_kernel = class
        .extends
        .as_ref()
        .and_then(|extends| extends.types.first())
        .is_some_and(|parent| {
            let written = bytes_to_str(parent.value());
            ctx.resolved_name_at(parent.span().start.offset)
                .unwrap_or(written)
                .trim_start_matches('\\')
                .eq_ignore_ascii_case(KERNEL)
        });
    if !is_kernel {
        return;
    }
    for member in class.members.iter() {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        let name = bytes_to_str(method.name.value);
        if name.eq_ignore_ascii_case("loadRoutes") {
            record_symfony_unreadable_routes(String::new(), ctx);
        } else if name.eq_ignore_ascii_case("getKernelParameters")
            && let MethodBody::Concrete(body) = &method.body
        {
            push_kernel_parameter_spans(body, ctx);
        }
    }
}

/// Declare the parameters a kernel's `getKernelParameters()` adds: the keys
/// of the arrays it builds (not of the arrays inside them), and the
/// offsets it sets.  A key built at runtime is declared as the pattern its
/// literal start makes (see [`literal_name_prefix`](crate::symbol_map::extraction::literal_name_prefix)).
fn push_kernel_parameter_spans(body: &Block<'_>, ctx: &mut ExtractionCtx<'_>) {
    let content = ctx.content;
    let mut spans = Vec::new();
    let mut nested: Vec<u32> = Vec::new();
    let mut declare = |key: &Expression<'_>| {
        let (name, start, end) = match resolved_string_literal(key, content) {
            Some((name, start, end)) => (name.to_string(), start as u32, end as u32),
            None => {
                let span = key.span();
                (
                    format!("{}*", literal_name_prefix(key, content)),
                    span.start.offset,
                    span.end.offset,
                )
            }
        };
        spans.push(SymbolSpan {
            start,
            end,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::ContainerParameter,
                key: name,
                is_write: true,
                is_optional: false,
            },
        });
    };
    crate::expr_walker::walk_block_expressions(body, &mut |expr| {
        match expr {
            Expression::Array(array) => {
                if nested.contains(&array.span().start.offset) {
                    return std::ops::ControlFlow::Continue(());
                }
                for element in array.elements.iter() {
                    if let ArrayElement::KeyValue(entry) = element {
                        declare(entry.key);
                        if let Expression::Array(inner) = entry.value {
                            nested.push(inner.span().start.offset);
                        }
                    }
                }
            }
            Expression::Assignment(assign) if assign.operator.is_assign() => {
                if let Expression::ArrayAccess(access) = assign.lhs {
                    declare(access.index);
                }
            }
            _ => {}
        }
        std::ops::ControlFlow::Continue(())
    });
    ctx.spans.extend(spans);
}

/// Record what a declaring call says its name is, keyed by the name's site
/// at `start`: the class of a configurator's `set('app.mailer',
/// Mailer::class)` or a builder's `register('app.mailer', Mailer::class)`,
/// the target of an `alias()` or `setAlias()`, the definition a
/// `setDefinition()` is given, and the value of a parameter.
pub(crate) fn record_symfony_declared_value(
    receiver: ReceiverClass,
    member_name: &str,
    start: u32,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let Some(Argument::Positional(value)) = argument_list.arguments.get(1) else {
        return;
    };
    let alias = |value: &Expression<'_>| {
        resolved_string_literal(value, ctx.content)
            .filter(|(target, _, _)| !target.is_empty())
            .map(|(target, _, _)| ContainerValue::Alias(crate::atom::atom(target)))
    };
    let value = match receiver {
        ReceiverClass::ConfiguratorSet | ReceiverClass::ParameterHolder => {
            configured_value(value.value, ctx)
        }
        ReceiverClass::ConfiguratorAlias => alias(value.value),
        ReceiverClass::ContainerBuilder if member_name.eq_ignore_ascii_case("setAlias") => {
            alias(value.value)
        }
        ReceiverClass::ContainerBuilder if member_name.eq_ignore_ascii_case("setDefinition") => {
            defined_value(value.value, ctx)
        }
        ReceiverClass::ContainerBuilder => configured_value(value.value, ctx)
            .filter(|value| matches!(value, ContainerValue::Class(_))),
        _ => None,
    };
    if let Some(value) = value {
        ctx.symfony_state
            .container_values
            .push(ContainerValueSite { start, value });
    }
}

/// What a `new Definition(Mailer::class)` or `new ChildDefinition('app.base')`
/// handed to `setDefinition()` builds the service from.
fn defined_value(value: &Expression<'_>, ctx: &ExtractionCtx<'_>) -> Option<ContainerValue> {
    let Expression::Instantiation(instantiation) = value else {
        return None;
    };
    let Expression::Identifier(identifier) = instantiation.class else {
        return None;
    };
    let written = bytes_to_str(identifier.value());
    let resolved = ctx
        .resolved_name_at(identifier.span().start.offset)
        .unwrap_or(written)
        .trim_start_matches('\\');
    let Some(Argument::Positional(first)) = instantiation.argument_list.as_ref()?.arguments.first()
    else {
        return None;
    };
    if resolved.eq_ignore_ascii_case(DEFINITION) {
        configured_value(first.value, ctx).filter(|value| matches!(value, ContainerValue::Class(_)))
    } else if resolved.eq_ignore_ascii_case(CHILD_DEFINITION) {
        resolved_string_literal(first.value, ctx.content)
            .filter(|(parent, _, _)| !parent.is_empty())
            .map(|(parent, _, _)| ContainerValue::Parent(crate::atom::atom(parent)))
    } else {
        None
    }
}

/// The site of the ID a configurator chain's `set()` names, when `object`
/// is that chain: the configurator methods in between (`->args()`,
/// `->tag()`) return the same service's configurator.
fn chained_service_start(object: &Expression<'_>, ctx: &mut ExtractionCtx<'_>) -> Option<u32> {
    let id = chained_service_id(object)?;
    let (_, start, _) = resolved_string_literal(id, ctx.content)?;
    uses_symfony_configurators(CONFIGURATOR_NS, ctx).then_some(start as u32)
}

/// The ID argument of the `set()` a configurator chain starts from, when
/// `object` is that chain.
fn chained_service_id<'a, 'arena>(
    object: &'a Expression<'arena>,
) -> Option<&'a Expression<'arena>> {
    let mut link = object;
    let set = loop {
        let Expression::Call(Call::Method(call)) = link else {
            return None;
        };
        if let ClassLikeMemberSelector::Identifier(name) = &call.method
            && name.value.eq_ignore_ascii_case(b"set")
        {
            break call;
        }
        link = call.object;
    };
    let Some(Argument::Positional(id)) = set.argument_list.arguments.first() else {
        return None;
    };
    Some(id.value)
}

/// Record the class a configurator's `->set('app.mailer')->class(Mailer::class)`
/// builds the service from, keyed by the ID the chain's `set()` names.
pub(super) fn record_configured_class(
    object: &Expression<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let Some(Argument::Positional(class)) = argument_list.arguments.first() else {
        return;
    };
    let Some(start) = chained_service_start(object, ctx) else {
        return;
    };
    if let Some(value @ ContainerValue::Class(_)) = configured_value(class.value, ctx) {
        ctx.symfony_state
            .container_values
            .push(ContainerValueSite { start, value });
    }
}

/// Record the service a configurator's `->set('app.cache')->parent('app.base')`
/// inherits its definition from, keyed by the ID the chain's `set()` names.
pub(super) fn record_configured_parent(
    object: &Expression<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let Some(Argument::Positional(parent)) = argument_list.arguments.first() else {
        return;
    };
    let Some((parent, _, _)) = resolved_string_literal(parent.value, ctx.content)
        .filter(|(parent, _, _)| !parent.is_empty())
    else {
        return;
    };
    let parent = crate::atom::atom(parent);
    let Some(start) = chained_service_start(object, ctx) else {
        return;
    };
    ctx.symfony_state.container_values.push(ContainerValueSite {
        start,
        value: ContainerValue::Parent(parent),
    });
}

/// Record that the service a configurator's `->set('app.cached')` chain
/// declares decorates the one its `->decorate('app.mailer')` names.  Either
/// ID may be a class, as `Mailer::class`.
pub(super) fn record_configured_decoration(
    object: &Expression<'_>,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let Some(Argument::Positional(decorated)) = argument_list.arguments.first() else {
        return;
    };
    let Some(decorator) = chained_service_id(object) else {
        return;
    };
    let service_id =
        |value: &Expression<'_>, ctx: &ExtractionCtx<'_>| match configured_value(value, ctx) {
            Some(ContainerValue::Class(class)) if !class.starts_with('%') => Some(class),
            _ => resolved_string_literal(value, ctx.content)
                .filter(|(id, _, _)| !id.is_empty())
                .map(|(id, _, _)| crate::atom::atom(id)),
        };
    let (Some(decorator), Some(decorated)) =
        (service_id(decorator, ctx), service_id(decorated.value, ctx))
    else {
        return;
    };
    if uses_symfony_configurators(CONFIGURATOR_NS, ctx) {
        ctx.symfony_state
            .service_decorations
            .push(ServiceDecoration {
                decorator,
                decorated,
            });
    }
}

/// Whether a configurator's `member_name` call may hold `%name%`
/// placeholders in its arguments from `from` on: a service's arguments,
/// bindings, method calls, properties, and factory, and the value a
/// `set()` gives a parameter or the class it gives a service.
pub(crate) fn placeholder_arguments_from(member_name: &str) -> Option<usize> {
    let is = |name: &str| member_name.eq_ignore_ascii_case(name);
    if is("set") {
        Some(1)
    } else if is("args")
        || is("arg")
        || is("bind")
        || is("call")
        || is("property")
        || is("factory")
        || is("configurator")
    {
        Some(0)
    } else {
        None
    }
}

/// Record the `%name%` placeholders in the strings a configurator call
/// passes, for the type engine to confirm the receiver is a configurator.
pub(super) fn record_configurator_placeholders(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let Some(from) = placeholder_arguments_from(member_name) else {
        return;
    };
    let mut found = Vec::new();
    for argument in argument_list.arguments.iter().skip(from) {
        placeholder_strings(argument.value(), &mut found);
    }
    if found.is_empty() || !uses_symfony_configurators(CONFIGURATOR_NS, ctx) {
        return;
    }
    for (start, end) in found {
        let Some(text) = ctx.content.get(start as usize..end as usize) else {
            continue;
        };
        crate::symfony::resources::for_each_parameter_placeholder(text, |kind, name, offset| {
            let start = start + offset as u32;
            ctx.typed_receiver_sites.push(TypedReceiverSite {
                start,
                end: start + name.len() as u32,
                key: name.to_string(),
                is_write: false,
                is_optional: false,
                guards: 0,
                receiver: if kind == StringKeyKind::Env {
                    ReceiverClass::ConfiguratorEnv
                } else {
                    ReceiverClass::ConfiguratorArgument
                },
            });
        });
    }
}

/// The contents of each string literal holding a `%` in `value`, and in
/// the arrays it builds, as byte ranges inside the quotes.
fn placeholder_strings(value: &Expression<'_>, found: &mut Vec<(u32, u32)>) {
    let elements = match value {
        Expression::Literal(Literal::String(string)) => {
            if string.raw.contains(&b'%') {
                found.push((string.span.start.offset + 1, string.span.end.offset - 1));
            }
            return;
        }
        Expression::Array(array) => &array.elements,
        Expression::LegacyArray(array) => &array.elements,
        _ => return,
    };
    for element in elements.iter() {
        match element {
            ArrayElement::Value(element) => placeholder_strings(element.value, found),
            ArrayElement::KeyValue(element) => placeholder_strings(element.value, found),
            _ => {}
        }
    }
}

/// What a configurator argument gives a service or parameter as: a class
/// (`Mailer::class`, or a string spelled as one), or a literal's type.
fn configured_value(value: &Expression<'_>, ctx: &ExtractionCtx<'_>) -> Option<ContainerValue> {
    use crate::php_type::PhpType;
    if let Some(identifier) = crate::parser::class_fetch_identifier(value) {
        let written = bytes_to_str(identifier.value());
        let resolved = ctx
            .resolved_name_at(identifier.span().start.offset)
            .unwrap_or(written);
        return Some(ContainerValue::Class(crate::atom::atom(
            resolved.trim_start_matches('\\'),
        )));
    }
    let ty = match value {
        Expression::Literal(Literal::String(_)) => {
            let (text, _, _) = resolved_string_literal(value, ctx.content)?;
            return Some(crate::symfony::container::string_value(text));
        }
        Expression::Literal(Literal::Integer(_)) => PhpType::int(),
        Expression::Literal(Literal::Float(_)) => PhpType::float(),
        Expression::Literal(Literal::True(_) | Literal::False(_)) => PhpType::bool(),
        Expression::Literal(Literal::Null(_)) => PhpType::null(),
        Expression::Array(_) | Expression::LegacyArray(_) => PhpType::array(),
        _ => return None,
    };
    Some(ContainerValue::Type(ty))
}
