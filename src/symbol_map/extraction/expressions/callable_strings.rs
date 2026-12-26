//! Function names a string holds where PHP expects a callable:
//! `array_map('App\format_price', $prices)`, `usort($rows, 'by_name')`.
//!
//! A string that names a static method (`'Foo::bar'`) is read wherever it
//! is written (see [`super::string_names`]); a bare name is as often plain
//! data, so it is read only in a parameter a built-in function declares
//! `callable`, in the one `is_callable()` asks about, or in one a framework
//! calls (see `crate::wordpress`).

use std::cmp::Ordering;

use super::*;
use crate::call_args::argument_at;
use crate::parser::resolved_string_literal;
use crate::symbol_map::CallbackOrigin;

/// The built-in functions with a parameter that takes a function's name as
/// a callable, and the position and name of each such parameter, sorted by
/// lowercase name for a binary search.
const BUILTIN_CALLABLE_PARAMETERS: &[(&str, &[(usize, &str)])] = &[
    ("array_all", &[(1, "callback")]),
    ("array_any", &[(1, "callback")]),
    ("array_filter", &[(1, "callback")]),
    ("array_find", &[(1, "callback")]),
    ("array_find_key", &[(1, "callback")]),
    ("array_map", &[(0, "callback")]),
    ("array_reduce", &[(1, "callback")]),
    ("array_walk", &[(1, "callback")]),
    ("array_walk_recursive", &[(1, "callback")]),
    ("call_user_func", &[(0, "callback")]),
    ("call_user_func_array", &[(0, "callback")]),
    ("forward_static_call", &[(0, "callback")]),
    ("forward_static_call_array", &[(0, "callback")]),
    ("header_register_callback", &[(0, "callback")]),
    ("is_callable", &[(0, "value")]),
    ("iterator_apply", &[(1, "callback")]),
    (
        "libxml_set_external_entity_loader",
        &[(0, "resolver_function")],
    ),
    ("mb_ereg_replace_callback", &[(1, "callback")]),
    ("ob_start", &[(0, "callback")]),
    ("preg_replace_callback", &[(1, "callback")]),
    ("readline_completion_function", &[(0, "callback")]),
    ("register_shutdown_function", &[(0, "callback")]),
    ("register_tick_function", &[(0, "callback")]),
    (
        "session_set_save_handler",
        &[
            (0, "open"),
            (1, "close"),
            (2, "read"),
            (3, "write"),
            (4, "destroy"),
            (5, "gc"),
            (6, "create_sid"),
            (7, "validate_sid"),
            (8, "update_timestamp"),
        ],
    ),
    ("set_error_handler", &[(0, "callback")]),
    ("set_exception_handler", &[(0, "callback")]),
    ("spl_autoload_register", &[(0, "callback")]),
    ("spl_autoload_unregister", &[(0, "callback")]),
    ("uasort", &[(1, "callback")]),
    ("uksort", &[(1, "callback")]),
    ("unregister_tick_function", &[(0, "callback")]),
    ("usort", &[(1, "callback")]),
];

/// The parameters of the function `name` (without a leading `\`) in which a
/// string names a function: those of PHP's own functions and of a
/// framework's.
pub(crate) fn callable_parameters(name: &str) -> &'static [(usize, &'static str)] {
    match callable_parameters_in(BUILTIN_CALLABLE_PARAMETERS, name) {
        [] => crate::wordpress::callable_parameters(name),
        parameters => parameters,
    }
}

/// The callable parameters of the function `name` (without a leading
/// `\`) in a sorted `table` of lowercase names, matched without regard to
/// case as PHP matches function names.
pub(crate) fn callable_parameters_in(
    table: &'static [(&'static str, &'static [(usize, &'static str)])],
    name: &str,
) -> &'static [(usize, &'static str)] {
    table
        .binary_search_by(|(entry, _)| cmp_folded(entry, name))
        .map_or(&[], |at| table[at].1)
}

/// Compare the lowercase `entry` with `name` as if `name` were lowercase.
fn cmp_folded(entry: &str, name: &str) -> Ordering {
    entry
        .bytes()
        .cmp(name.bytes().map(|byte| byte.to_ascii_lowercase()))
}

/// Record the function names the string arguments of a call to the
/// function written `written` hold in its callable parameters.
///
/// A name qualified with a namespace of its own names some other function;
/// an unqualified one falls back to PHP's global one.
pub(super) fn emit_callable_argument_spans(
    written: &str,
    argument_list: &ArgumentList<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    let name = written.strip_prefix('\\').unwrap_or(written);
    if name.contains('\\') {
        return;
    }
    let compared =
        name.eq_ignore_ascii_case("is_callable") || crate::wordpress::compares_callback(name);
    for &(index, parameter) in callable_parameters(name) {
        if let Some(argument) = argument_at(argument_list, index, parameter.as_bytes())
            && let Some(mut span) = callable_function_span(argument, content)
        {
            if compared && let SymbolKind::FunctionCall { callback, .. } = &mut span.kind {
                *callback = Some(CallbackOrigin::Compared);
            }
            spans.push(span);
        }
    }
    crate::wordpress::emit_callback_entry_spans(name, argument_list, content, spans);
}

/// Record the function name the string `Closure::fromCallable()` is given
/// holds.  `class` is the name the call's class resolved to.
pub(super) fn emit_from_callable_span(
    class: &str,
    method: &str,
    argument_list: &ArgumentList<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    if method.eq_ignore_ascii_case("fromCallable")
        && strip_fqn_prefix(class).eq_ignore_ascii_case("Closure")
        && let Some(argument) = argument_at(argument_list, 0, b"callback")
        && let Some(span) = callable_function_span(argument, content)
    {
        spans.push(span);
    }
}

/// The span over the function a string literal `expr`, read as a callable,
/// names: its whole contents, which PHP reads as a fully qualified name,
/// so the span's name carries the leading `\` that makes it global.
///
/// A `'Class::method'` string is read wherever it is written, and is left
/// to that.
pub(crate) fn callable_function_span(expr: &Expression<'_>, content: &str) -> Option<SymbolSpan> {
    let (value, start, end) = resolved_string_literal(expr, content)?;
    let name = value.strip_prefix('\\').unwrap_or(value);
    if name.is_empty() || !name.split('\\').all(is_identifier) {
        return None;
    }
    Some(SymbolSpan {
        start: start as u32,
        end: end as u32,
        kind: SymbolKind::FunctionCall {
            name: crate::atom::atom(&format!("\\{name}")),
            is_definition: false,
            is_docblock_reference: false,
            callback: Some(CallbackOrigin::Callable),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builtin_table_is_sorted_and_lowercase() {
        for pair in BUILTIN_CALLABLE_PARAMETERS.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{} before {}", pair[0].0, pair[1].0);
        }
        for (name, _) in BUILTIN_CALLABLE_PARAMETERS {
            assert_eq!(*name, name.to_ascii_lowercase());
        }
    }

    #[test]
    fn a_function_is_found_whatever_its_case() {
        assert_eq!(
            callable_parameters_in(BUILTIN_CALLABLE_PARAMETERS, "USort"),
            &[(1, "callback")]
        );
        assert!(callable_parameters_in(BUILTIN_CALLABLE_PARAMETERS, "strlen").is_empty());
    }
}
