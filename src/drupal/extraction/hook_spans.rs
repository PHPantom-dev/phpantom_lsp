//! The Drupal hooks a function or method implements, and the hooks calls
//! invoke.

use super::route_spans::push_name_parts;
use crate::parser::resolved_string_literal;
use crate::symbol_map::extraction::prelude::*;
use crate::symbol_map::extraction::{attribute_arguments, attributes_named};
use crate::symbol_map::{ReceiverClass, StringKeyKind, TypedReceiverSite};

const HOOK_ATTRIBUTE: &str = "Drupal\\Core\\Hook\\Attribute\\Hook";

/// The attributes that change an implementation declared elsewhere.
const HOOK_TARGET_ATTRIBUTES: [&str; 2] = [
    "Drupal\\Core\\Hook\\Attribute\\ReorderHook",
    "Drupal\\Core\\Hook\\Attribute\\RemoveHook",
];

/// Whether the first parameter, `hook`, of the attribute class `attribute`
/// names a hook.
pub(crate) fn is_hook_attribute(attribute: &str) -> bool {
    let attribute = attribute.trim_start_matches('\\');
    std::iter::once(&HOOK_ATTRIBUTE)
        .chain(&HOOK_TARGET_ATTRIBUTES)
        .any(|known| known.eq_ignore_ascii_case(attribute))
}

/// Record the hook a `hook_<name>()` function of an `*.api.php` file
/// documents.  The span covers the name after `hook_`, so the function's
/// own span still answers on `hook_`.
pub(crate) fn emit_drupal_hook_doc_span(function: &Function<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.drupal || ctx.drupal_state.file != crate::drupal::hooks::DrupalFile::Api {
        return;
    }
    let name = bytes_to_str(function.name.value);
    let Some(hook) = name.strip_prefix("hook_").filter(|hook| !hook.is_empty()) else {
        return;
    };
    let start = function.name.span.start.offset + 5;
    ctx.spans.push(SymbolSpan {
        start,
        end: start + hook.len() as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::DrupalHook,
            key: hook.to_string(),
            is_write: true,
            is_optional: false,
        },
    });
}

/// The attributes that keep Drupal's hook collector from reading a
/// procedural function: it implements its hook through a hook class.
const LEGACY_HOOK_ATTRIBUTES: [&str; 3] = [
    "Drupal\\Core\\Hook\\Attribute\\LegacyHook",
    "Drupal\\Core\\Hook\\Attribute\\LegacyModuleImplementsAlter",
    "Drupal\\Core\\Hook\\Attribute\\LegacyRequirementsHook",
];
const SCAN_STOP_ATTRIBUTE: &str = "Drupal\\Core\\Hook\\Attribute\\ProceduralHookScanStop";

/// Record the hook a global function of an extension's procedural file
/// implements, named `<extension>_<hook>` the way Drupal's hook collector
/// reads it: the file's own extension first, then every extension of its
/// group, longest first.  The span covers the hook after the extension, so
/// the function's own span still answers on the extension part.
pub(crate) fn emit_drupal_procedural_hook_span(
    function: &Function<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    let crate::drupal::hooks::DrupalFile::Procedural(procedural) = &ctx.drupal_state.file else {
        return;
    };
    if !ctx.drupal || ctx.drupal_state.hook_scan_stopped {
        return;
    }
    if attributes_named(&function.attribute_lists, SCAN_STOP_ATTRIBUTE, ctx)
        .next()
        .is_some()
    {
        ctx.drupal_state.hook_scan_stopped = true;
        return;
    }
    let is_legacy = LEGACY_HOOK_ATTRIBUTES.iter().any(|legacy| {
        attributes_named(&function.attribute_lists, legacy, ctx)
            .next()
            .is_some()
    });
    let namespaced = ctx
        .resolved_name_at(function.name.span.start.offset)
        .is_some_and(|fqn| fqn.trim_start_matches('\\').contains('\\'));
    if is_legacy || namespaced {
        return;
    }
    let name = bytes_to_str(function.name.value);
    let hook_of = |extension: &str| {
        name.strip_prefix(extension)?
            .strip_prefix('_')
            .filter(|hook| !hook.is_empty())
    };
    // Only the file's own extension names an update function or a post
    // update, which Drupal reads by the extension that owns the file.
    let found = if procedural.post_update {
        hook_of(&procedural.extension)
            .filter(|hook| hook.starts_with("post_update_"))
            .map(|hook| (procedural.extension.len(), hook))
    } else {
        hook_of(&procedural.extension)
            .map(|hook| (procedural.extension.len(), hook))
            .or_else(|| {
                procedural.group.iter().find_map(|extension| {
                    hook_of(extension)
                        .filter(|hook| !starts_with_update_number(hook))
                        .map(|hook| (extension.len(), hook))
                })
            })
    };
    let Some((prefix, hook)) = found else {
        return;
    };
    let start = function.name.span.start.offset + prefix as u32 + 1;
    let collected = !procedural.post_update
        && !crate::drupal::hooks::NOT_COLLECTED.contains(&hook)
        && !starts_with_update_number(hook)
        && !ends_with_update_number(name);
    let role = crate::drupal::sites::HookRole::Implementation {
        extension: crate::atom::atom(&name[..prefix]),
        is_theme: Some(procedural.is_theme),
        collected,
    };
    let key = hook.to_string();
    ctx.drupal_state
        .hooks
        .push(crate::drupal::sites::HookSite { start, role });
    ctx.spans.push(SymbolSpan {
        start,
        end: start + key.len() as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::DrupalHook,
            key,
            is_write: false,
            is_optional: false,
        },
    });
}

/// `update_` followed by digits only, at the end: an update function.
fn ends_with_update_number(name: &str) -> bool {
    let digits = name.trim_end_matches(|c: char| c.is_ascii_digit());
    digits.len() < name.len() && digits.ends_with("update_")
}

/// `update_` followed by a digit: an update function, which only the
/// extension that owns the file names.
fn starts_with_update_number(hook: &str) -> bool {
    hook.strip_prefix("update_")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Record the hooks the `#[Hook]` attributes of a hook class implement:
/// one on a method implements the hook for that method, one on the class
/// for `__invoke()` or the `method:` it names.  Drupal discovers hook
/// classes under an extension's `src/Hook`, whose namespace is
/// `Drupal\<extension>\Hook`; a `module:` argument implements the hook for
/// that extension instead.  The `#[ReorderHook]` and `#[RemoveHook]` beside
/// them name a hook without implementing it.
pub(crate) fn emit_drupal_hook_attribute_spans(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    use crate::drupal::sites::HookRole;
    if !ctx.drupal || ctx.drupal_state.file == crate::drupal::hooks::DrupalFile::Test {
        return;
    }
    let Some(extension) = ctx
        .resolved_name_at(class.name.span.start.offset)
        .and_then(crate::drupal::hooks::hook_class_extension)
        .map(crate::atom::atom)
    else {
        return;
    };
    let methods = class.members.iter().filter_map(|member| match member {
        ClassLikeMember::Method(method) => Some(&method.attribute_lists),
        _ => None,
    });
    let mut found = Vec::new();
    for attribute_lists in std::iter::once(&class.attribute_lists).chain(methods) {
        for attribute in attributes_named(attribute_lists, HOOK_ATTRIBUTE, ctx) {
            let mut hook = None;
            let mut module = None;
            for (parameter, value) in attribute_arguments(attribute, &["hook", "method", "module"])
            {
                match parameter {
                    "hook" => hook = resolved_string_literal(value, ctx.content),
                    "module" => module = resolved_string_literal(value, ctx.content),
                    _ => {}
                }
            }
            if let Some((key, start, end)) = hook.filter(|(key, _, _)| !key.is_empty()) {
                let extension = module
                    .map(|(module, _, _)| crate::atom::atom(module))
                    .unwrap_or(extension);
                let role = HookRole::Implementation {
                    extension,
                    is_theme: None,
                    collected: true,
                };
                found.push((key.to_string(), start as u32, end as u32, role));
            }
        }
        for target in HOOK_TARGET_ATTRIBUTES {
            for attribute in attributes_named(attribute_lists, target, ctx) {
                let hook = attribute_arguments(attribute, &["hook"])
                    .into_iter()
                    .find(|(parameter, _)| *parameter == "hook")
                    .and_then(|(_, value)| resolved_string_literal(value, ctx.content));
                if let Some((key, start, end)) = hook.filter(|(key, _, _)| !key.is_empty()) {
                    found.push((key.to_string(), start as u32, end as u32, HookRole::Target));
                }
            }
        }
    }
    for (key, start, end, role) in found {
        ctx.drupal_state
            .hooks
            .push(crate::drupal::sites::HookSite { start, role });
        ctx.spans.push(SymbolSpan {
            start,
            end,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::DrupalHook,
                key,
                is_write: false,
                is_optional: false,
            },
        });
    }
}

/// A method invoking hooks: where its hook name is, whether that name is
/// an alter type (`form` for `form_alter`), and where the extension it is
/// limited to is.
pub(super) struct HookInvoker {
    pub(super) method: &'static str,
    pub(super) hook: usize,
    pub(super) alter: bool,
    pub(super) extension: Option<usize>,
}

const fn invoker(
    method: &'static str,
    hook: usize,
    alter: bool,
    extension: Option<usize>,
) -> HookInvoker {
    HookInvoker {
        method,
        hook,
        alter,
        extension,
    }
}

/// The module handler's invoking methods, which reach modules and
/// profiles.
pub(super) const MODULE_INVOKERS: [HookInvoker; 7] = [
    invoker("invoke", 1, false, Some(0)),
    invoker("invokeAll", 0, false, None),
    invoker("invokeAllWith", 0, false, None),
    invoker("invokeDeprecated", 2, false, Some(1)),
    invoker("invokeAllDeprecated", 1, false, None),
    invoker("alter", 0, true, None),
    invoker("alterDeprecated", 1, true, None),
];

/// The theme manager's invoking methods, which reach themes.
pub(super) const THEME_INVOKERS: [HookInvoker; 4] = [
    invoker("invoke", 1, false, Some(0)),
    invoker("invokeAllWith", 0, false, None),
    invoker("alter", 0, true, None),
    invoker("alterForTheme", 1, true, None),
];

/// What a call of `method` invokes in its positional argument `index`:
/// the receiver it needs, and whether the argument is an alter type.
pub(crate) fn hook_invocation(method: &str, index: usize) -> Option<(ReceiverClass, bool)> {
    let find = |invokers: &'static [HookInvoker]| {
        invokers
            .iter()
            .find(|invoker| invoker.method.eq_ignore_ascii_case(method) && invoker.hook == index)
    };
    match (find(&MODULE_INVOKERS), find(&THEME_INVOKERS)) {
        (Some(invoker), Some(_)) => Some((ReceiverClass::Hooks, invoker.alter)),
        (Some(invoker), None) => Some((ReceiverClass::ModuleHooks, invoker.alter)),
        (None, Some(invoker)) => Some((ReceiverClass::ThemeHooks, invoker.alter)),
        (None, None) => None,
    }
}

/// Record the hooks a call may invoke, for the type engine to confirm
/// against its receiver: a module handler's or a theme manager's.  An
/// alter type names the hook `<type>_alter`, and a list of them names one
/// hook each.
pub(crate) fn record_drupal_hook_invocations(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal
        || ctx.drupal_state.file == crate::drupal::hooks::DrupalFile::Test
        || !matches!(
            member_name.as_bytes().first(),
            Some(b'i' | b'a' | b'I' | b'A')
        )
    {
        return;
    }
    let positional: Vec<&Expression<'_>> = argument_list
        .arguments
        .iter()
        .map_while(|argument| match argument {
            Argument::Positional(positional) => Some(positional.value),
            Argument::Named(_) => None,
        })
        .collect();
    let find = |invokers: &'static [HookInvoker]| {
        invokers
            .iter()
            .find(|invoker| invoker.method.eq_ignore_ascii_case(member_name))
    };
    // The methods both have take their arguments in the same places; only
    // the type engine tells which one a call is on.
    let (invoker, receiver) = match (find(&MODULE_INVOKERS), find(&THEME_INVOKERS)) {
        (Some(invoker), Some(_)) => (invoker, ReceiverClass::Hooks),
        (Some(invoker), None) => (invoker, ReceiverClass::ModuleHooks),
        (None, Some(invoker)) => (invoker, ReceiverClass::ThemeHooks),
        (None, None) => return,
    };
    let Some(hook) = positional.get(invoker.hook) else {
        return;
    };
    let extension = invoker
        .extension
        .and_then(|at| positional.get(at))
        .and_then(|value| resolved_string_literal(value, ctx.content))
        .map(|(extension, _, _)| crate::atom::atom(extension));
    let names: Vec<(String, usize, usize)> = match hook {
        Expression::Array(array) if invoker.alter => array
            .elements
            .iter()
            .filter_map(|element| match element {
                ArrayElement::Value(value) => resolved_string_literal(value.value, ctx.content)
                    .map(|(name, start, end)| (name.to_string(), start, end)),
                _ => None,
            })
            .collect(),
        _ => resolved_string_literal(hook, ctx.content)
            .map(|(name, start, end)| (name.to_string(), start, end))
            .into_iter()
            .collect(),
    };
    for (name, start, end) in names.into_iter().filter(|(name, _, _)| !name.is_empty()) {
        let key = if invoker.alter {
            format!("{name}_alter")
        } else {
            name
        };
        ctx.typed_receiver_sites.push(TypedReceiverSite {
            start: start as u32,
            end: end as u32,
            key,
            is_write: true,
            is_optional: false,
            guards: 0,
            receiver,
        });
        ctx.drupal_state.hooks.push(crate::drupal::sites::HookSite {
            start: start as u32,
            role: crate::drupal::sites::HookRole::Invocation { extension },
        });
    }
}

/// Record the invoking calls of the core methods that fire hooks under
/// computed names, with the shape of the name each builds (see
/// [`crate::drupal::computed_hooks`]).  A hook name held in a variable is
/// all `*`; an alter call adds `_alter`, and a list of alter types gives
/// one shape each.
pub(crate) fn emit_drupal_computed_hook_sites(
    members: &Sequence<'_, ClassLikeMember<'_>>,
    name_offset: u32,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal || ctx.drupal_state.file == crate::drupal::hooks::DrupalFile::Test {
        return;
    }
    let Some(class) = ctx
        .resolved_name_at(name_offset)
        .filter(|class| crate::drupal::computed_hooks::is_computing_class(class))
        .map(str::to_string)
    else {
        return;
    };
    for member in members.iter() {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        let method_name = bytes_to_str(method.name.value);
        if !crate::drupal::computed_hooks::is_computing_method(&class, method_name) {
            continue;
        }
        let mut calls = Vec::new();
        mago_syntax::walker::Walker::walk_method(&InvokingCallWalker, method, &mut calls);
        for (receiver, callee, arguments) in calls {
            let positional: Vec<&Expression<'_>> = arguments
                .arguments
                .iter()
                .map_while(|argument| match argument {
                    Argument::Positional(positional) => Some(positional.value),
                    Argument::Named(_) => None,
                })
                .collect();
            let invoker = MODULE_INVOKERS
                .iter()
                .chain(THEME_INVOKERS.iter())
                .find(|invoker| invoker.method.eq_ignore_ascii_case(callee));
            let Some(invoker) = invoker else {
                continue;
            };
            let Some(hook) = positional.get(invoker.hook) else {
                continue;
            };
            // The receiver's spelling says which group a call reaches: the
            // theme manager calls its own `alterForTheme()`, and the module
            // handler and the theme manager are injected under their names.
            let receiver_text = expr_to_subject_text(receiver);
            let themes = if callee.eq_ignore_ascii_case("alterForTheme")
                || receiver_text.contains("themeManager")
                || (receiver_text == "$this"
                    && class
                        .trim_start_matches('\\')
                        .ends_with("Theme\\ThemeManager"))
            {
                Some(true)
            } else if receiver_text.contains("moduleHandler") {
                Some(false)
            } else {
                None
            };
            let parts: Vec<&Expression<'_>> = match hook {
                Expression::Array(array) => array
                    .elements
                    .iter()
                    .filter_map(|element| match element {
                        ArrayElement::Value(value) => Some(value.value),
                        _ => None,
                    })
                    .collect(),
                _ => vec![*hook],
            };
            for part in parts {
                let mut shape = String::new();
                push_name_parts(part, &mut shape);
                if invoker.alter {
                    shape.push_str("_alter");
                }
                let span = part.span();
                ctx.drupal_state
                    .computed_hooks
                    .push(crate::drupal::sites::ComputedHookSite {
                        method: crate::atom::atom(method_name),
                        start: span.start.offset,
                        end: span.end.offset,
                        shape,
                        alter: invoker.alter,
                        themes,
                    });
            }
        }
    }
}

/// The method calls of a method body.
struct InvokingCallWalker;

/// A method call: its receiver, its name, and its arguments.
type FoundCall<'ast, 'arena> = (
    &'ast Expression<'arena>,
    &'arena str,
    &'ast ArgumentList<'arena>,
);

impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, Vec<FoundCall<'ast, 'arena>>>
    for InvokingCallWalker
{
    crate::ast_walk::iterative_binary_walk!(Vec<FoundCall<'ast, 'arena>>);

    fn walk_in_method_call(
        &self,
        call: &'ast MethodCall<'arena>,
        calls: &mut Vec<FoundCall<'ast, 'arena>>,
    ) {
        if let ClassLikeMemberSelector::Identifier(name) = &call.method {
            calls.push((call.object, bytes_to_str(name.value), &call.argument_list));
        }
    }
}
