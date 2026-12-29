//! Config keys: the `config()` helper, the `Config` facade, and the config
//! repository the helper or the container returns, which both read keys and
//! write them.

use super::*;

/// Emit the config-key span for a call on the config repository, marking
/// `Config::set('…')` as a write: it declares the key it names, so the key
/// need not exist in any `config/*.php` file.  `Config::has('…')` asks
/// whether the key exists, so a key it does not find is the answer rather
/// than a typo, and its span is optional.
///
/// `getMany()` is the one member of the family that takes a list rather than
/// a key, so it names as many keys as the list holds.
pub(crate) fn try_emit_laravel_config_key_span(
    member_name: &str,
    argument_list: &ArgumentList<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    if member_name.eq_ignore_ascii_case("getMany") {
        if let Some(keys) = argument_expr_for_parameter(argument_list, "keys") {
            try_emit_config_array_spans(keys, false, content, spans);
        }
        return;
    }
    let Some(key) = argument_expr_for_parameter(argument_list, "key") else {
        return;
    };
    let is_write = member_name.eq_ignore_ascii_case("set");
    if is_write && try_emit_config_array_spans(key, true, content, spans) {
        return;
    }
    push_string_key_span(
        crate::symbol_map::StringKeyKind::Config,
        is_write,
        member_name.eq_ignore_ascii_case("has"),
        key,
        content,
        spans,
    );
}

/// Emit the config-key spans for the `config()` helper, which both reads and
/// writes: `config('app.name')` names the key it reads, while
/// `config(['app.name' => 'Acme'])` declares every key it lists.
pub(crate) fn try_emit_laravel_config_helper_spans(
    argument_list: &ArgumentList<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    let Some(key) = argument_expr_for_parameter(argument_list, "key") else {
        return;
    };
    if try_emit_config_array_spans(key, true, content, spans) {
        return;
    }
    push_string_key_span(
        crate::symbol_map::StringKeyKind::Config,
        false,
        false,
        key,
        content,
        spans,
    );
}

/// The config keys `expr` writes when it is one of the calls a file's write
/// spans are read from: the array form of the `config()` helper, and `set()`
/// on the config repository or on the `Config` facade.
///
/// The service-provider scan reads a provider's writes through here rather
/// than building the provider's whole symbol map, so a key a package
/// declares from its provider instead of a config file (`laravel/sanctum`
/// adds its guard this way) is judged by the same rules as a project's own.
pub(crate) fn config_keys_written_by(expr: &Expression<'_>, content: &str) -> Vec<String> {
    let mut spans = Vec::new();
    match expr {
        Expression::Call(Call::Function(call)) => {
            if let Expression::Identifier(ident) = call.function
                && strip_fqn_prefix(bytes_to_str(ident.value())).eq_ignore_ascii_case("config")
            {
                try_emit_laravel_config_helper_spans(&call.argument_list, content, &mut spans);
            }
        }
        Expression::Call(Call::Method(call)) => {
            if let ClassLikeMemberSelector::Identifier(method) = &call.method
                && is_laravel_config_repository_call(call.object, bytes_to_str(method.value))
            {
                try_emit_laravel_config_key_span(
                    bytes_to_str(method.value),
                    &call.argument_list,
                    content,
                    &mut spans,
                );
            }
        }
        Expression::Call(Call::NullSafeMethod(call)) => {
            if let ClassLikeMemberSelector::Identifier(method) = &call.method
                && is_laravel_config_repository_call(call.object, bytes_to_str(method.value))
            {
                try_emit_laravel_config_key_span(
                    bytes_to_str(method.value),
                    &call.argument_list,
                    content,
                    &mut spans,
                );
            }
        }
        Expression::Call(Call::StaticMethod(call)) => {
            if let Expression::Identifier(class) = call.class
                && is_config_facade_name(strip_fqn_prefix(bytes_to_str(class.value())))
                && let ClassLikeMemberSelector::Identifier(method) = &call.method
                && is_config_repository_method(bytes_to_str(method.value))
            {
                try_emit_laravel_config_key_span(
                    bytes_to_str(method.value),
                    &call.argument_list,
                    content,
                    &mut spans,
                );
            }
        }
        _ => {}
    }
    spans
        .into_iter()
        .filter_map(|span| match span.kind {
            SymbolKind::StringKey {
                key,
                is_write: true,
                ..
            } => Some(key),
            _ => None,
        })
        .collect()
}

/// Whether a static call's class, as written, is the `Config` facade.
pub(crate) fn is_config_facade_name(name: &str) -> bool {
    matches_laravel_facade(name, "Config")
}

/// Push a config-key span for every key the array `argument` of a
/// `set()`- or `getMany()`-shaped call names, reporting whether that
/// argument was an array at all so a caller can fall back to the
/// single-key spelling.
///
/// A `set()` array is written (`['app.name' => 'Acme']`), and only its key
/// side names a config path. A `getMany()` array is read and takes both
/// spellings the repository accepts: a bare entry is the key itself, and a
/// key/value entry names the key on the left with the default it falls back
/// to on the right.
fn try_emit_config_array_spans(
    argument: &Expression<'_>,
    is_write: bool,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) -> bool {
    let Some(elements) = crate::parser::array_literal_elements(argument) else {
        return false;
    };
    for element in elements.iter() {
        let key = match element {
            ArrayElement::KeyValue(kv) => kv.key,
            // A bare entry is a key only where the array is read; on the
            // write side it carries no key to name.
            ArrayElement::Value(value) if !is_write => value.value,
            _ => continue,
        };
        push_string_key_span(
            crate::symbol_map::StringKeyKind::Config,
            is_write,
            false,
            key,
            content,
            spans,
        );
    }
    true
}

/// Returns `true` if `name` is a method on Laravel's `Repository` config
/// contract that accepts config keys — one as its first argument, or a list
/// of them in the case of `getMany()`.
pub(crate) fn is_config_repository_method(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "has"
            | "get"
            | "getmany"
            | "string"
            | "integer"
            | "float"
            | "boolean"
            | "array"
            | "collection"
            | "set"
            | "prepend"
            | "push"
    )
}

/// Whether `object` is the config repository as source spells it and
/// `member_name` one of its methods that take a config key, e.g.
/// `config()->get('app.name')`.
pub(crate) fn is_laravel_config_repository_call(
    object: &Expression<'_>,
    member_name: &str,
) -> bool {
    is_config_repository_method(member_name) && is_config_repository_expr(object)
}

/// Whether `object` is the config repository: what the `config()` helper
/// returns, or the container's `config` entry (`$this->app['config']`).
pub(crate) fn is_config_repository_expr(object: &Expression<'_>) -> bool {
    is_config_helper_call(object)
        || container_entry_key(object).is_some_and(|key| {
            matches!(key, Expression::Literal(Literal::String(literal))
                if literal.value == Some(b"config"))
        })
}

/// Whether `object` is a call to the `config()` (or `\config()`) helper.
fn is_config_helper_call(object: &Expression<'_>) -> bool {
    matches!(object, Expression::Call(Call::Function(func_call))
        if matches!(func_call.function, Expression::Identifier(ident)
            if strip_fqn_prefix(bytes_to_str(ident.value())).eq_ignore_ascii_case("config")))
}
