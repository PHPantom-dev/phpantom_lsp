//! The render elements a Drupal class declares, the elements, theme hooks
//! and libraries a render array names.

use super::plugin_spans::{PluginMarker, emit_drupal_plugin_spans};
use crate::parser::resolved_string_literal;
use crate::symbol_map::StringKeyKind;
use crate::symbol_map::extraction::prelude::*;
use mago_syntax::cst::sequence::TokenSeparatedSequence;

const RENDER_ELEMENT_MARKERS: [PluginMarker; 2] = [
    PluginMarker {
        attribute: "Drupal\\Core\\Render\\Attribute\\RenderElement",
        annotation: "@RenderElement(",
    },
    PluginMarker {
        attribute: "Drupal\\Core\\Render\\Attribute\\FormElement",
        annotation: "@FormElement(",
    },
];

/// Record the render element `class` declares: a span over its ID, and
/// the class beside it.
pub(crate) fn emit_drupal_render_element_spans(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    emit_drupal_plugin_spans(
        class,
        &RENDER_ELEMENT_MARKERS,
        StringKeyKind::DrupalRenderElement,
        ctx,
    );
}

/// Record the render element name a `'#type' => 'x'` entry of an array
/// literal reads.
pub(crate) fn emit_drupal_render_element_reads(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal_state.type_keys {
        return;
    }
    for element in elements.iter() {
        if let ArrayElement::KeyValue(entry) = element {
            push_render_element_read(entry.key, entry.value, ctx);
        }
    }
}

/// Record the render element name a `$form['x']['#type'] = 'x'`
/// assignment reads.
pub(crate) fn emit_drupal_render_element_assignment(
    assign: &Assignment<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal_state.type_keys || !assign.operator.is_assign() {
        return;
    }
    if let Expression::ArrayAccess(access) = assign.lhs {
        push_render_element_read(access.index, assign.rhs, ctx);
    }
}

/// Record `value` as the render element name it reads when `key` is the
/// literal `#type` and `value` a string literal.
fn push_render_element_read(
    key: &Expression<'_>,
    value: &Expression<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !resolved_string_literal(key, ctx.content).is_some_and(|(key, _, _)| key == "#type") {
        return;
    }
    let Some((name, start, end)) = resolved_string_literal(value, ctx.content) else {
        return;
    };
    ctx.spans.push(SymbolSpan {
        start: start as u32,
        end: end as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::DrupalRenderElement,
            key: name.to_string(),
            is_write: false,
            is_optional: false,
        },
    });
}

/// Record the theme hooks a render array literal names: its `#theme`, a
/// string or a list of names, and its `#theme_wrappers`, a list of names or
/// of names keying their own variables.  When `#theme` is one name, every
/// other `#` key may pass one of the hook's variables, which is decided
/// when it is looked up, and the array is a render of the hook's templates
/// (a [`TwigContextSite`](crate::twig::sites::TwigContextSite) keyed by the
/// `#theme` value's span) passing those keys without the `#`.
pub(crate) fn emit_drupal_render_array_spans(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal_state.theme_keys {
        return;
    }
    let mut hook = None;
    let mut keys = Vec::new();
    for element in elements.iter() {
        let ArrayElement::KeyValue(entry) = element else {
            continue;
        };
        let Some((key, start, end)) = resolved_string_literal(entry.key, ctx.content) else {
            continue;
        };
        match key {
            "#theme" => {
                hook = resolved_string_literal(entry.value, ctx.content);
                push_theme_hook_spans(entry.value, false, ctx);
            }
            "#theme_wrappers" => push_theme_hook_spans(entry.value, true, ctx),
            _ if key.len() > 1 && key.starts_with('#') && !is_render_api_key(key) => {
                let span = entry.value.span();
                keys.push((key, start, end, (span.start.offset, span.end.offset)));
            }
            _ => {}
        }
    }
    let Some((hook, hook_start, _)) = hook else {
        return;
    };
    let vars: Vec<crate::twig::sites::TwigContextVar> = keys
        .iter()
        .filter(|(key, ..)| crate::twig::variables::is_twig_variable_name(&key[1..]))
        .map(
            |(key, start, end, (value_start, value_end))| crate::twig::sites::TwigContextVar {
                name: crate::atom::atom(&key[1..]),
                start: *start as u32 + 1,
                end: *end as u32,
                value: crate::twig::sites::TwigContextValue::Expression {
                    start: *value_start,
                    end: *value_end,
                },
            },
        )
        .collect();
    if !vars.is_empty() {
        ctx.twig_facts
            .contexts
            .push(crate::twig::sites::TwigContextSite {
                template_start: hook_start as u32,
                vars,
                shape: None,
            });
    }
    for (key, start, end, _) in keys {
        ctx.spans.push(SymbolSpan {
            start: start as u32,
            end: end as u32,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::DrupalThemeHookVariable,
                key: crate::drupal::theme_hooks::theme_variable_key(hook, &key[1..]),
                is_write: false,
                is_optional: false,
            },
        });
    }
}

/// The render array keys Drupal's renderer reads itself, which no theme
/// hook declares as a variable, sorted.
pub(super) const RENDER_API_KEYS: [&str; 23] = [
    "#access",
    "#access_callback",
    "#after_build",
    "#allowed_tags",
    "#attached",
    "#cache",
    "#cache_properties",
    "#create_placeholder",
    "#defaults_loaded",
    "#lazy_builder",
    "#markup",
    "#plain_text",
    "#post_render",
    "#pre_render",
    "#prefix",
    "#printed",
    "#process",
    "#render_children",
    "#sorted",
    "#states",
    "#suffix",
    "#type",
    "#weight",
];

fn is_render_api_key(key: &str) -> bool {
    RENDER_API_KEYS.binary_search(&key).is_ok()
}

/// Record the theme hooks `$build['#theme'] = …` and
/// `$build['#theme_wrappers'] = …` name.
pub(crate) fn emit_drupal_render_array_assignment(
    assignment: &Assignment<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal_state.theme_keys || !assignment.operator.is_assign() {
        return;
    }
    let Expression::ArrayAccess(access) = assignment.lhs else {
        return;
    };
    match resolved_string_literal(access.index, ctx.content) {
        Some(("#theme", _, _)) => push_theme_hook_spans(assignment.rhs, false, ctx),
        Some(("#theme_wrappers", _, _)) => push_theme_hook_spans(assignment.rhs, true, ctx),
        _ => {}
    }
}

/// Record the theme hook names `value` holds: a string, or the strings of a
/// list, and for `#theme_wrappers` the keys of a keyed list.
fn push_theme_hook_spans(value: &Expression<'_>, wrappers: bool, ctx: &mut ExtractionCtx<'_>) {
    let push = |name: &Expression<'_>, ctx: &mut ExtractionCtx<'_>| {
        if let Some((key, start, end)) = resolved_string_literal(name, ctx.content) {
            ctx.spans.push(SymbolSpan {
                start: start as u32,
                end: end as u32,
                kind: SymbolKind::StringKey {
                    kind: StringKeyKind::DrupalThemeHook,
                    key: key.to_string(),
                    is_write: false,
                    is_optional: false,
                },
            });
        }
    };
    let Some(elements) = crate::parser::array_literal_elements(value) else {
        push(value, ctx);
        return;
    };
    for element in elements.iter() {
        match element {
            ArrayElement::Value(item) => push(item.value, ctx),
            ArrayElement::KeyValue(entry) if wrappers => push(entry.key, ctx),
            _ => {}
        }
    }
}

// ─── Libraries ──────────────────────────────────────────────────────────────

/// The key a render array attaches its assets under.
const ATTACHED: &str = "#attached";

/// The key of the libraries among them.
const LIBRARY: &str = "library";

/// Record the libraries an array literal attaches: the `library` list of
/// its `'#attached'` entry.
pub(crate) fn emit_drupal_attached_array_spans(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal_state.attached {
        return;
    }
    for element in elements.iter() {
        if let ArrayElement::KeyValue(entry) = element
            && is_literal_key(entry.key, ATTACHED, ctx.content)
        {
            push_attached_libraries(entry.value, ctx);
        }
    }
}

/// Record the libraries an assignment into a render array's `#attached`
/// attaches: `$build['#attached']['library'][] = '…'`, a whole `library`
/// list, or a whole `#attached` array.
pub(crate) fn emit_drupal_attached_assignment_spans(
    assign: &Assignment<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal_state.attached || !assign.operator.is_assign() {
        return;
    }
    match assign.lhs {
        Expression::ArrayAppend(append)
            if accesses_keys(append.array, &[ATTACHED, LIBRARY], ctx.content) =>
        {
            push_library(assign.rhs, ctx);
        }
        lhs if accesses_keys(lhs, &[ATTACHED, LIBRARY], ctx.content) => {
            push_library_list(assign.rhs, ctx);
        }
        lhs if accesses_keys(lhs, &[ATTACHED], ctx.content) => {
            push_attached_libraries(assign.rhs, ctx);
        }
        _ => {}
    }
}

/// Whether `expression` is an array access whose last offsets are the
/// string literals `keys`, in order.
pub(super) fn accesses_keys(mut expression: &Expression<'_>, keys: &[&str], content: &str) -> bool {
    for key in keys.iter().rev() {
        let Expression::ArrayAccess(access) = expression else {
            return false;
        };
        if !is_literal_key(access.index, key, content) {
            return false;
        }
        expression = access.array;
    }
    true
}

/// Whether `expression` is the string literal `key`.
pub(super) fn is_literal_key(expression: &Expression<'_>, key: &str, content: &str) -> bool {
    resolved_string_literal(expression, content).is_some_and(|(found, _, _)| found == key)
}

/// Record the libraries of the `library` list of an `#attached` array
/// literal.
fn push_attached_libraries(attached: &Expression<'_>, ctx: &mut ExtractionCtx<'_>) {
    let Some(entries) = crate::parser::array_literal_elements(attached) else {
        return;
    };
    for entry in entries.iter() {
        if let ArrayElement::KeyValue(entry) = entry
            && is_literal_key(entry.key, LIBRARY, ctx.content)
        {
            push_library_list(entry.value, ctx);
        }
    }
}

/// Record the libraries of a list literal of them.
fn push_library_list(list: &Expression<'_>, ctx: &mut ExtractionCtx<'_>) {
    let Some(items) = crate::parser::array_literal_elements(list) else {
        return;
    };
    for item in items.iter() {
        if let ArrayElement::Value(item) = item {
            push_library(item.value, ctx);
        }
    }
}

/// Record the library a string literal names.
fn push_library(expression: &Expression<'_>, ctx: &mut ExtractionCtx<'_>) {
    let Some((name, start, end)) = resolved_string_literal(expression, ctx.content) else {
        return;
    };
    if crate::drupal::libraries::is_library_name(name) {
        ctx.spans.push(SymbolSpan {
            start: start as u32,
            end: end as u32,
            kind: SymbolKind::StringKey {
                kind: StringKeyKind::DrupalLibrary,
                key: name.to_string(),
                is_write: false,
                is_optional: false,
            },
        });
    }
}
