//! The plugins a Drupal class declares, the plugin managers that discover
//! them, and the plugin IDs calls name.

use super::{annotation_entries, doc_annotations};
use crate::drupal::sites::{
    PluginClassSite, PluginDeclarationSite, PluginManagerSite, StaticPluginSite,
};
use crate::parser::resolved_string_literal;
use crate::symbol_map::docblock::get_docblock_text_with_offset;
use crate::symbol_map::extraction::prelude::*;
use crate::symbol_map::extraction::{attribute_arguments, attributes_named};
use crate::symbol_map::{ReceiverClass, StringKeyKind, TypedReceiverSite};
use crate::symfony::extraction::message_class;

/// A Drupal plugin attribute and the annotation older code writes instead.
pub(super) struct PluginMarker {
    pub(super) attribute: &'static str,
    /// The annotation's opening, matched by short name, the way Drupal's
    /// annotation discovery reads it.
    pub(super) annotation: &'static str,
}

/// Record the plugin ID `class` declares by one of the `markers`, as a key
/// of `kind`, with the class it is written on.  An attribute wins over an
/// annotation, as in Drupal's discovery.
pub(super) fn emit_drupal_plugin_spans(
    class: &Class<'_>,
    markers: &[PluginMarker],
    kind: StringKeyKind,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal {
        return;
    }
    let mut found = Vec::new();
    for marker in markers {
        for attribute in attributes_named(&class.attribute_lists, marker.attribute, ctx) {
            let id = attribute_arguments(attribute, &["id"])
                .into_iter()
                .find(|(parameter, _)| *parameter == "id")
                .and_then(|(_, value)| resolved_string_literal(value, ctx.content));
            if let Some((key, start, end)) = id {
                found.push((key.to_string(), start as u32, end as u32));
            }
        }
    }
    if found.is_empty()
        && let Some((doc, offset)) = get_docblock_text_with_offset(ctx.trivias, ctx.content, class)
        && let Some((start, end)) = markers.iter().find_map(|marker| {
            let at = doc.find(marker.annotation)?;
            annotation_plugin_id(doc, at + marker.annotation.len())
        })
    {
        found.push((
            doc[start..end].to_string(),
            offset + start as u32,
            offset + end as u32,
        ));
    }
    found.retain(|(key, _, _)| !key.is_empty());
    if found.is_empty() {
        return;
    }
    let Some(fqn) = ctx
        .resolved_name_at(class.name.span.start.offset)
        .map(|fqn| crate::atom::atom(fqn.trim_start_matches('\\')))
    else {
        return;
    };
    for (key, start, end) in found {
        ctx.spans.push(SymbolSpan {
            start,
            end,
            kind: SymbolKind::StringKey {
                kind,
                key,
                is_write: true,
                is_optional: false,
            },
        });
        ctx.drupal_state
            .plugin_classes
            .push(PluginClassSite { start, class: fqn });
    }
}

/// The range of the ID a plugin annotation whose arguments start at `from`
/// in `doc` declares: its first argument when that is a string
/// (`@RenderElement("details")`), else its `id = "…"`.
fn annotation_plugin_id(doc: &str, from: usize) -> Option<(usize, usize)> {
    let rest = doc.get(from..)?;
    let first = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '*');
    if let Some(quoted) = first.strip_prefix('"') {
        let start = doc.len() - quoted.len();
        return Some((start, start + quoted.find('"')?));
    }
    annotation_entries(doc, from)
        .into_iter()
        .find(|entry| entry.path.is_empty() && entry.key == "id" && entry.quoted)
        .map(|entry| (entry.value_start, entry.value_end))
}

/// Record the ID each attribute of `class`, and the first annotation of its
/// docblock, give it, when the class is in a `Drupal\` namespace: the
/// plugins among them are told apart later, by the plugin types the
/// project's plugin managers declare (see [`crate::drupal::plugins`]).
pub(crate) fn emit_drupal_plugin_declarations(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.drupal {
        return;
    }
    let Some(fqn) = ctx
        .resolved_name_at(class.name.span.start.offset)
        .map(|fqn| fqn.trim_start_matches('\\'))
        .filter(|fqn| fqn.starts_with("Drupal\\"))
        .map(crate::atom::atom)
    else {
        return;
    };
    for attribute in class
        .attribute_lists
        .iter()
        .flat_map(|list| list.attributes.iter())
    {
        // Plugin attributes take the ID first, by name or by place.  One
        // that is no string, such as a class constant, is recorded empty:
        // its plugin type then has a plugin whose ID is not known.
        let arguments = attribute_arguments(attribute, &["id"]);
        let Some(value) = arguments
            .iter()
            .find(|(parameter, _)| *parameter == "id")
            .map(|(_, value)| *value)
        else {
            continue;
        };
        // A field type's item list class.
        let list_class = arguments
            .iter()
            .find(|(parameter, _)| *parameter == "list_class")
            .and_then(|(_, value)| message_class(value, ctx))
            .map(|class| crate::atom::atom(&class));
        let (id, start, end) = match resolved_string_literal(value, ctx.content) {
            Some((id, start, end)) if !id.is_empty() => (id, start, end),
            Some(_) => continue,
            None => {
                let span = value.span();
                ("", span.start.offset as usize, span.end.offset as usize)
            }
        };
        let written = bytes_to_str(attribute.name.value());
        let marker = ctx
            .resolved_name_at(attribute.name.span().start.offset)
            .unwrap_or(written)
            .trim_start_matches('\\');
        ctx.drupal_state.plugins.push(PluginDeclarationSite {
            start: start as u32,
            end: end as u32,
            id: id.to_string(),
            class: fqn,
            marker: crate::atom::atom(marker),
            is_annotation: false,
            doc_start: start as u32,
            doc_end: end as u32,
            list_class,
        });
    }
    let Some((doc, offset)) = get_docblock_text_with_offset(ctx.trivias, ctx.content, class) else {
        return;
    };
    if let Some((name, from, (start, end))) = doc_annotations(doc)
        .find_map(|(name, from)| Some((name, from, annotation_plugin_id(doc, from)?)))
        .filter(|(_, _, (start, end))| start < end)
    {
        let list_class = annotation_entries(doc, from)
            .into_iter()
            .find(|entry| entry.path.is_empty() && entry.key == "list_class" && entry.quoted)
            .map(|entry| {
                crate::atom::atom(doc[entry.value_start..entry.value_end].trim_start_matches('\\'))
            })
            .filter(|class| !class.is_empty());
        ctx.drupal_state.plugins.push(PluginDeclarationSite {
            start: offset + start as u32,
            end: offset + end as u32,
            id: doc[start..end].to_string(),
            class: fqn,
            marker: crate::atom::atom(name),
            is_annotation: true,
            doc_start: offset,
            doc_end: offset + doc.len() as u32,
            list_class,
        });
    }
}

/// Record the plugin type a plugin manager's constructor declares by the
/// call it makes to its parent's: `parent::__construct('Plugin/Block',
/// $namespaces, $module_handler, BlockPluginInterface::class, Block::class,
/// 'Drupal\Core\Block\Annotation\Block')`.  Whether the parent is
/// `DefaultPluginManager` is told later, when the types are read.
pub(crate) fn emit_drupal_plugin_manager(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.drupal {
        return;
    }
    let Some(body) = class.members.iter().find_map(|member| match member {
        ClassLikeMember::Method(method)
            if bytes_to_str(method.name.value).eq_ignore_ascii_case("__construct") =>
        {
            match &method.body {
                MethodBody::Concrete(body) => Some(body),
                MethodBody::Abstract(_) => None,
            }
        }
        _ => None,
    }) else {
        return;
    };
    const PARAMETERS: [&str; 6] = [
        "subdir",
        "namespaces",
        "module_handler",
        "plugin_interface",
        "plugin_definition_attribute_name",
        "plugin_definition_annotation_name",
    ];
    let Some(arguments) = body.statements.iter().find_map(|statement| {
        let Statement::Expression(statement) = statement else {
            return None;
        };
        let Expression::Call(Call::StaticMethod(call)) = statement.expression else {
            return None;
        };
        let ClassLikeMemberSelector::Identifier(method) = &call.method else {
            return None;
        };
        (matches!(call.class, Expression::Parent(_))
            && bytes_to_str(method.value).eq_ignore_ascii_case("__construct"))
        .then_some(&call.argument_list)
    }) else {
        return;
    };
    let argument = |wanted: usize| {
        arguments
            .arguments
            .iter()
            .enumerate()
            .find_map(|(index, argument)| match argument {
                Argument::Positional(positional) if index == wanted => Some(positional.value),
                Argument::Named(named) if bytes_to_str(named.name.value) == PARAMETERS[wanted] => {
                    Some(named.value)
                }
                _ => None,
            })
    };
    let Some((subdir, _, _)) = argument(0)
        .and_then(|value| resolved_string_literal(value, ctx.content))
        .filter(|(subdir, _, _)| !subdir.is_empty())
    else {
        return;
    };
    let Some(fqn) = ctx
        .resolved_name_at(class.name.span.start.offset)
        .map(|fqn| crate::atom::atom(fqn.trim_start_matches('\\')))
    else {
        return;
    };
    let class_at = |index: usize| {
        argument(index)
            .and_then(|value| message_class(value, ctx))
            .map(|name| crate::atom::atom(&name))
    };
    let discovery = read_manager_discovery(class, ctx);
    let site = PluginManagerSite {
        class: fqn,
        subdir: subdir.to_string(),
        fifth: class_at(4),
        sixth: class_at(5),
        sets_discovery: discovery.sets_discovery,
        decorates_discovery: discovery.decorates,
        static_plugins: discovery.static_plugins,
    };
    ctx.drupal_state.plugin_managers.push(site);
}

/// The decorators a manager's `getDiscovery()` may wrap its parent's
/// discovery in without finding plugins no class or [`StaticPluginSite`]
/// declares: derivatives are read from their base plugin's ID, and a static
/// decorator's plugins from the `setDefinition()` calls the class makes.
const ADDITIVE_DISCOVERY_DECORATORS: [&str; 3] = [
    "Drupal\\Component\\Plugin\\Discovery\\StaticDiscoveryDecorator",
    "Drupal\\Component\\Plugin\\Discovery\\DerivativeDiscoveryDecorator",
    "Drupal\\Core\\Plugin\\Discovery\\ContainerDerivativeDiscoveryDecorator",
];

/// How a plugin manager class finds its plugins, beyond what its parent's
/// discovery reads.
#[derive(Default)]
struct ManagerDiscovery {
    /// It may find plugins no class or `setDefinition()` call declares.
    sets_discovery: bool,
    /// It declares a `getDiscovery()` that only decorates its parent's.
    decorates: bool,
    static_plugins: Vec<StaticPluginSite>,
}

/// Read how the plugin manager `class` sets its discovery: each assignment
/// to `$this->discovery`, the `getDiscovery()` it declares, and the plugins
/// it declares by `setDefinition('id', [...])`.
///
/// A `getDiscovery()` that starts from `parent::getDiscovery()`, wraps it in
/// [`ADDITIVE_DISCOVERY_DECORATORS`] only, and returns `$this->discovery`
/// still finds every plugin the default discovery does, plus the ones a
/// `setDefinition()` with a literal ID adds, as core's constraint manager
/// does for Symfony's constraints.  Any other shape may find plugins
/// nothing here declares.
fn read_manager_discovery(class: &Class<'_>, ctx: &ExtractionCtx<'_>) -> ManagerDiscovery {
    use mago_syntax::cst::Node;
    let is_this_discovery = |expr: &Expression<'_>| {
        matches!(expr, Expression::Access(Access::Property(access))
            if matches!(access.object, Expression::Variable(Variable::Direct(variable)) if variable.name == b"$this")
                && matches!(&access.property, ClassLikeMemberSelector::Identifier(name) if name.value == b"discovery"))
    };
    let is_parent_discovery = |expr: &Expression<'_>| {
        matches!(expr, Expression::Call(Call::StaticMethod(call))
            if matches!(call.class, Expression::Parent(_))
                && matches!(&call.method, ClassLikeMemberSelector::Identifier(name)
                    if bytes_to_str(name.value).eq_ignore_ascii_case("getDiscovery")))
    };
    let is_additive_decorator = |expr: &Expression<'_>| {
        let Expression::Instantiation(instantiation) = expr else {
            return false;
        };
        let Expression::Identifier(identifier) = instantiation.class else {
            return false;
        };
        let written = bytes_to_str(identifier.value());
        let resolved = ctx
            .resolved_name_at(identifier.span().start.offset)
            .unwrap_or(written)
            .trim_start_matches('\\');
        ADDITIVE_DISCOVERY_DECORATORS
            .iter()
            .any(|decorator| decorator.eq_ignore_ascii_case(resolved))
            && instantiation
                .argument_list
                .as_ref()
                .and_then(|arguments| arguments.arguments.first())
                .is_some_and(|first| is_this_discovery(first.value()))
    };

    let mut discovery = ManagerDiscovery::default();
    let mut starts_from_parent = false;
    let mut declares_get_discovery = false;
    crate::parser::for_each_concrete_method(class.members.as_slice(), |method, body| {
        let is_get_discovery = bytes_to_str(method.name.value).eq_ignore_ascii_case("getDiscovery");
        declares_get_discovery |= is_get_discovery;
        crate::parser::for_each_node_with_ancestors(Node::Block(body), |node, _| match node {
            Node::Assignment(assignment) if is_this_discovery(assignment.lhs) => {
                if !is_get_discovery || !assignment.operator.is_assign() {
                    discovery.sets_discovery = true;
                } else if is_parent_discovery(assignment.rhs) {
                    starts_from_parent = true;
                } else if !is_additive_decorator(assignment.rhs) {
                    discovery.sets_discovery = true;
                }
            }
            Node::Return(statement) if is_get_discovery => {
                if !statement.value.is_some_and(is_this_discovery) {
                    discovery.sets_discovery = true;
                }
            }
            Node::MethodCall(call)
                if matches!(&call.method, ClassLikeMemberSelector::Identifier(name)
                    if bytes_to_str(name.value).eq_ignore_ascii_case("setDefinition")) =>
            {
                let mut arguments = call.argument_list.arguments.iter();
                let id = arguments
                    .next()
                    .and_then(|first| resolved_string_literal(first.value(), ctx.content))
                    .filter(|(id, _, _)| !id.is_empty());
                // A plugin is its ID and its class: one whose either is
                // unreadable leaves what the manager finds unknown.
                let class = arguments
                    .next()
                    .and_then(|definition| {
                        crate::parser::array_literal_elements(definition.value())
                    })
                    .and_then(|entries| {
                        entries.iter().find_map(|entry| match entry {
                            ArrayElement::KeyValue(entry)
                                if resolved_string_literal(entry.key, ctx.content)
                                    .is_some_and(|(key, _, _)| key == "class") =>
                            {
                                message_class(entry.value, ctx)
                            }
                            _ => None,
                        })
                    });
                match (id, class) {
                    (Some((id, _, _)), Some(class)) => {
                        discovery.static_plugins.push(StaticPluginSite {
                            id: id.to_string(),
                            class: crate::atom::atom(&class),
                        });
                    }
                    _ => discovery.sets_discovery = true,
                }
            }
            _ => {}
        });
    });
    if declares_get_discovery && !starts_from_parent {
        discovery.sets_discovery = true;
    }
    discovery.decorates = declares_get_discovery && !discovery.sets_discovery;
    if discovery.sets_discovery {
        // What the class finds is unknown anyway.
        discovery.static_plugins.clear();
    }
    discovery
}

/// Record the plugin IDs a method call names by its arguments rather than
/// by its receiver alone: the widget or formatter the `type` of
/// `setDisplayOptions('form' | 'view', [...])` names, for the type engine to
/// confirm the receiver is a field definition.
pub(crate) fn record_drupal_plugin_sites(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal || !member_name.eq_ignore_ascii_case("setDisplayOptions") {
        return;
    }
    let mut arguments = argument_list.arguments.iter();
    let (Some(Argument::Positional(display)), Some(Argument::Positional(options))) =
        (arguments.next(), arguments.next())
    else {
        return;
    };
    let Some(manager) = resolved_string_literal(display.value, ctx.content)
        .and_then(|(display, _, _)| crate::drupal::plugins::display_manager(display))
    else {
        return;
    };
    let Some(entries) = crate::parser::array_literal_elements(options.value) else {
        return;
    };
    for entry in entries.iter() {
        let ArrayElement::KeyValue(entry) = entry else {
            continue;
        };
        if !resolved_string_literal(entry.key, ctx.content).is_some_and(|(key, _, _)| key == "type")
        {
            continue;
        }
        if let Some((id, start, end)) = resolved_string_literal(entry.value, ctx.content) {
            ctx.typed_receiver_sites.push(TypedReceiverSite {
                start: start as u32,
                end: end as u32,
                key: crate::drupal::plugins::plugin_key(manager, id),
                is_write: false,
                is_optional: false,
                guards: 0,
                receiver: ReceiverClass::FieldDisplayOptions,
            });
        }
    }
}

/// Record the field type `BaseFieldDefinition::create('string')` names.
pub(crate) fn emit_drupal_static_plugin_span(
    class: &str,
    method: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal {
        return;
    }
    let Some(manager) = crate::drupal::plugins::static_call_manager(class, method) else {
        return;
    };
    let Some((id, start, end)) = crate::call_args::first_param_arg(argument_list, "type")
        .and_then(|argument| resolved_string_literal(argument.value(), ctx.content))
    else {
        return;
    };
    ctx.spans.push(SymbolSpan {
        start: start as u32,
        end: end as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::DrupalPlugin,
            key: crate::drupal::plugins::plugin_key(manager, id),
            is_write: false,
            is_optional: crate::drupal::plugins::may_catch_missing_plugin(ctx.content),
        },
    });
}
