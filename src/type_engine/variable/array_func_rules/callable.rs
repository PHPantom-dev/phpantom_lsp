//! Reading the function or method a callable names out of its source text.

/// The function a callable string names (`'intval'`, `"\\strlen"`), with
/// any leading namespace separator stripped.
///
/// PHP resolves a callable string against the global namespace, ignoring
/// the calling file's `use` table, so the name needs no further
/// qualification. Returns `None` for anything that is not a plain quoted
/// name: a `'Foo::bar'` string or a `[$obj, 'method']` pair names a method,
/// which the callers here do not resolve.
pub(in crate::type_engine) fn callable_string_function_name(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    let inner = trimmed
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .or_else(|| {
            trimmed
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
        })?;
    let name = inner.trim_start_matches('\\');
    let is_name = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '\\');
    is_name.then_some(name)
}

/// An arrow function that passes its `arity` parameters on to the callable
/// written as `callback`, so a callback that names a function or method
/// instead of spelling out a closure can be resolved as the call it stands
/// for: `'strval'` becomes `fn ($a) => \strval($a)`, `[$this, 'm']`
/// becomes `fn ($a) => $this->m($a)`, `self::m(...)` becomes
/// `fn ($a) => self::m($a)`.
///
/// `None` for a closure literal and any other expression, including a
/// variable holding a callable.
pub(in crate::type_engine) fn callable_invocation_arrow(
    callback: &str,
    arity: usize,
) -> Option<String> {
    let callee = named_callable_callee(callback)?;
    let params: Vec<String> = (0..arity).map(|i| format!("$__phpantom_cb{i}")).collect();
    let params = params.join(", ");
    Some(format!("fn ({params}) => {callee}({params})"))
}

/// The callee a callable that names a function or method is called through,
/// as source text: `'strval'` is `\strval`, `[$this, 'm']` is `$this->m`,
/// `self::m(...)` is `self::m`.
///
/// `None` for a closure literal and any other expression, including a
/// variable holding a callable.
pub(crate) fn named_callable_callee(callback: &str) -> Option<String> {
    // A string callable may write its namespace separators escaped
    // (`'App\\make'`), which name the same function.
    let unescape = |name: &str| name.replace(r"\\", r"\");
    let callback = callback.trim();
    if let Some(prefix) = callback.strip_suffix("(...)") {
        // A closure literal invoked as a first-class callable is not a
        // name, and neither is anything `new` builds.
        if prefix.trim_start().starts_with(['(', '[']) {
            return None;
        }
        Some(prefix.trim_end().to_string())
    } else if let Some(name) = callable_string_function_name(callback) {
        Some(format!(r"\{}", unescape(name).trim_start_matches('\\')))
    } else if let Some((class, method)) = callable_string_static_method(callback) {
        Some(format!(
            r"\{}::{method}",
            unescape(class).trim_start_matches('\\')
        ))
    } else {
        array_callable_callee(callback)
    }
}

/// The class and method a `'Class::method'` callable string names.
fn callable_string_static_method(text: &str) -> Option<(&str, &str)> {
    let inner = text
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .or_else(|| {
            text.strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
        })?;
    let (class, method) = inner.split_once("::")?;
    let class = class.trim_start_matches('\\');
    let is_ident = |s: &str, allow_sep: bool| {
        !s.is_empty()
            && !s.starts_with(|c: char| c.is_ascii_digit())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || (allow_sep && c == '\\'))
    };
    (is_ident(class, true) && is_ident(method, false)).then_some((class, method))
}

/// The callee an array callable (`[$obj, 'method']`, `[Foo::class,
/// 'method']`, `['Foo', 'method']`, `[__CLASS__, 'method']`) calls,
/// written so a call can be appended: `$obj->method`, `Foo::method`.
fn array_callable_callee(text: &str) -> Option<String> {
    let inner = text
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .or_else(|| {
            let rest = text
                .get(..5)?
                .eq_ignore_ascii_case("array")
                .then(|| &text[5..])?;
            rest.trim_start()
                .strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
        })?;
    let parts = crate::text_scan::split_top_level_commas(inner);
    let parts: Vec<&str> = parts
        .iter()
        .map(|part| crate::text_scan::trim_php_trivia(part))
        .filter(|part| !part.is_empty())
        .collect();
    let [receiver, method] = parts.as_slice() else {
        return None;
    };
    let method = callable_string_function_name(method).filter(|m| !m.contains('\\'))?;
    let is_var = |s: &str| {
        s.strip_prefix('$').is_some_and(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
    };
    if is_var(receiver) {
        return Some(format!("{receiver}->{method}"));
    }
    if receiver.eq_ignore_ascii_case("__CLASS__") {
        return Some(format!("self::{method}"));
    }
    if let Some(class) = receiver
        .strip_suffix("::class")
        .filter(|class| !class.is_empty() && !class.contains(['$', '(', ' ']))
    {
        return Some(format!("{class}::{method}"));
    }
    let class = callable_string_function_name(receiver)?.replace(r"\\", r"\");
    Some(format!(r"\{}::{method}", class.trim_start_matches('\\')))
}
