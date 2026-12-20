//! The callbacks WordPress's functions take as a function's name: a hook's
//! listener (`add_action('init', 'acme_boot')`), a shortcode's or an admin
//! page's renderer, and the callbacks an arguments array lists under keys
//! WordPress calls (`register_rest_route()`'s `'callback'` and
//! `'permission_callback'`, a setting's `'sanitize_callback'`).
//!
//! The stubs declare these parameters `callable` in PHPDoc only, so the
//! extraction reads them from the tables here rather than from a signature.

use mago_syntax::cst::{ArgumentList, ArrayElement, Expression};

use crate::call_args::argument_at;
use crate::parser::resolved_string_literal;
use crate::symbol_map::SymbolSpan;
use crate::symbol_map::extraction::{callable_function_span, callable_parameters_in};

/// WordPress's functions with a parameter that takes a callback, and the
/// position and name of each, sorted by name.
const CALLABLE_PARAMETERS: &[(&str, &[(usize, &str)])] = &[
    ("add_action", &[(1, "callback")]),
    ("add_comments_page", &[(4, "callback")]),
    ("add_dashboard_page", &[(4, "callback")]),
    ("add_feed", &[(1, "callback")]),
    ("add_filter", &[(1, "callback")]),
    ("add_links_page", &[(4, "callback")]),
    ("add_management_page", &[(4, "callback")]),
    ("add_media_page", &[(4, "callback")]),
    ("add_menu_page", &[(4, "callback")]),
    ("add_meta_box", &[(2, "callback")]),
    ("add_options_page", &[(4, "callback")]),
    ("add_pages_page", &[(4, "callback")]),
    ("add_plugins_page", &[(4, "callback")]),
    ("add_posts_page", &[(4, "callback")]),
    ("add_settings_field", &[(2, "callback")]),
    ("add_settings_section", &[(2, "callback")]),
    ("add_shortcode", &[(1, "callback")]),
    ("add_submenu_page", &[(5, "callback")]),
    ("add_theme_page", &[(4, "callback")]),
    ("add_users_page", &[(4, "callback")]),
    ("has_action", &[(1, "callback")]),
    ("has_filter", &[(1, "callback")]),
    ("map_deep", &[(1, "callback")]),
    ("register_activation_hook", &[(1, "callback")]),
    ("register_deactivation_hook", &[(1, "callback")]),
    ("register_uninstall_hook", &[(1, "callback")]),
    ("remove_action", &[(1, "callback")]),
    ("remove_filter", &[(1, "callback")]),
    (
        "wp_add_dashboard_widget",
        &[(2, "callback"), (3, "control_callback")],
    ),
    ("wp_embed_register_handler", &[(2, "callback")]),
];

/// The functions in [`CALLABLE_PARAMETERS`] that only compare their
/// callback with the ones hooked, never call it, sorted by name.
const COMPARING_FUNCTIONS: &[&str] =
    &["has_action", "has_filter", "remove_action", "remove_filter"];

/// The functions that take an arguments array listing callbacks under
/// [`CALLBACK_KEYS`], and the position and name of that parameter, sorted
/// by name.
const CALLBACK_ARRAY_PARAMETERS: &[(&str, &[(usize, &str)])] = &[
    ("register_block_type", &[(1, "args")]),
    ("register_meta", &[(2, "args")]),
    ("register_post_meta", &[(2, "args")]),
    ("register_post_type", &[(1, "args")]),
    ("register_rest_field", &[(2, "args")]),
    ("register_rest_route", &[(2, "args")]),
    ("register_setting", &[(2, "args")]),
    ("register_taxonomy", &[(2, "args")]),
    ("register_term_meta", &[(2, "args")]),
];

/// The keys an arguments array lists a callback under, at any depth (a
/// REST route's arguments nest under `'args'`, one array per argument,
/// and a route may list several endpoints).
const CALLBACK_KEYS: &[&str] = &[
    "auth_callback",
    "callback",
    "get_callback",
    "meta_box_cb",
    "permission_callback",
    "register_meta_box_cb",
    "render_callback",
    "sanitize_callback",
    "update_callback",
    "update_count_callback",
    "validate_callback",
];

/// The parameters of the WordPress function `name` that take a callback.
pub(crate) fn callable_parameters(name: &str) -> &'static [(usize, &'static str)] {
    callable_parameters_in(CALLABLE_PARAMETERS, name)
}

/// Whether the WordPress function `name` only compares its callback with
/// the ones hooked, so a function the callback names need not exist.
pub(crate) fn compares_callback(name: &str) -> bool {
    COMPARING_FUNCTIONS
        .iter()
        .any(|function| function.eq_ignore_ascii_case(name))
}

/// Record the function names the arguments array of a call to the
/// WordPress function `name` lists under its callback keys.
pub(crate) fn emit_callback_entry_spans(
    name: &str,
    argument_list: &ArgumentList<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    let &[(index, parameter)] = callable_parameters_in(CALLBACK_ARRAY_PARAMETERS, name) else {
        return;
    };
    let Some(args) = argument_at(argument_list, index, parameter.as_bytes()) else {
        return;
    };
    let mut arrays: Vec<&Expression<'_>> = vec![args];
    while let Some(array) = arrays.pop() {
        let Some(elements) = crate::parser::array_literal_elements(array) else {
            continue;
        };
        for element in elements.iter() {
            match element {
                ArrayElement::KeyValue(entry) => {
                    let is_callback_key = resolved_string_literal(entry.key, content)
                        .is_some_and(|(key, _, _)| CALLBACK_KEYS.contains(&key));
                    if is_callback_key
                        && let Some(span) = callable_function_span(entry.value, content)
                    {
                        spans.push(span);
                    } else {
                        arrays.push(entry.value);
                    }
                }
                ArrayElement::Value(item) => arrays.push(item.value),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_are_sorted() {
        for table in [CALLABLE_PARAMETERS, CALLBACK_ARRAY_PARAMETERS] {
            for pair in table.windows(2) {
                assert!(pair[0].0 < pair[1].0, "{} before {}", pair[0].0, pair[1].0);
            }
        }
    }
}
