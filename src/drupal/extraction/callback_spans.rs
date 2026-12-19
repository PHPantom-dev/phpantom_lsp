//! The methods and functions a form or render array's callbacks name.

use super::render_spans::{accesses_keys, is_literal_key};
use crate::drupal::forms::{
    AJAX, AJAX_CALLBACK, CALLBACK_KEYS, CALLBACK_LIST_KEYS, LAZY_BUILDER, RENDER_CALLBACK_KEYS,
    VALUE_CALLBACK,
};
use crate::drupal::sites::{CallbackKey, CallbackShape, DrupalCallbackSite};
use crate::parser::resolved_string_literal;
use crate::symbol_map::StringKeyKind;
use crate::symbol_map::extraction::prelude::*;
use mago_syntax::cst::sequence::TokenSeparatedSequence;

/// Whether `content` quotes a key Drupal reads a callback under, found in
/// one pass over its `#`s.
pub(crate) fn has_callback_key(content: &str) -> bool {
    let bytes = content.as_bytes();
    memchr::memchr_iter(b'#', bytes).any(|at| {
        at > 0 && matches!(bytes[at - 1], b'\'' | b'"') && {
            let rest = &bytes[at..];
            CALLBACK_LIST_KEYS
                .iter()
                .chain(&CALLBACK_KEYS)
                .chain([&LAZY_BUILDER, &AJAX])
                .any(|key| {
                    rest.starts_with(key.as_bytes())
                        && matches!(rest.get(key.len()), Some(b'\'' | b'"'))
                })
        }
    })
}

/// Record the callbacks an array literal's entries name under the keys
/// Drupal reads callbacks from.
pub(crate) fn emit_drupal_callback_spans(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal_state.callback_keys {
        return;
    }
    for element in elements.iter() {
        if let ArrayElement::KeyValue(entry) = element
            && let Some((key, _, _)) = resolved_string_literal(entry.key, ctx.content)
        {
            push_keyed_callbacks(key, entry.value, ctx);
        }
    }
}

/// Record the callbacks an assignment into a form or render array names:
/// `$form['#submit'][] = …`, a whole list or callback under its key, and
/// `$form['x']['#ajax']['callback'] = …`.
pub(crate) fn emit_drupal_callback_assignment(
    assign: &Assignment<'_>,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !ctx.drupal_state.callback_keys || !assign.operator.is_assign() {
        return;
    }
    match assign.lhs {
        Expression::ArrayAppend(append) => {
            if let Expression::ArrayAccess(access) = append.array
                && let Some((key, _, _)) = resolved_string_literal(access.index, ctx.content)
                && CALLBACK_LIST_KEYS.contains(&key)
            {
                push_callback(assign.rhs, callback_key(key), ctx);
            }
        }
        Expression::ArrayAccess(access) => {
            let Some((key, _, _)) = resolved_string_literal(access.index, ctx.content) else {
                return;
            };
            if key == AJAX_CALLBACK && accesses_keys(access.array, &[AJAX], ctx.content) {
                push_callback(assign.rhs, CallbackKey::Form, ctx);
            } else if let Expression::ArrayAccess(list) = access.array
                && let Some((list_key, _, _)) = resolved_string_literal(list.index, ctx.content)
                && CALLBACK_LIST_KEYS.contains(&list_key)
            {
                // `$form['#entity_builders']['name'] = …`, a keyed entry.
                push_callback(assign.rhs, callback_key(list_key), ctx);
            } else {
                push_keyed_callbacks(key, assign.rhs, ctx);
            }
        }
        _ => {}
    }
}

/// How Drupal calls the callbacks under the callback key `key`.
fn callback_key(key: &str) -> CallbackKey {
    if key == VALUE_CALLBACK {
        CallbackKey::Value
    } else if RENDER_CALLBACK_KEYS.contains(&key) {
        CallbackKey::Render
    } else {
        CallbackKey::Form
    }
}

/// Record the callbacks `value`, written under `key`, names.
fn push_keyed_callbacks(key: &str, value: &Expression<'_>, ctx: &mut ExtractionCtx<'_>) {
    if CALLBACK_KEYS.contains(&key) {
        push_callback(value, callback_key(key), ctx);
        return;
    }
    let lazy_builder = key == LAZY_BUILDER;
    if !lazy_builder && key != AJAX && !CALLBACK_LIST_KEYS.contains(&key) {
        return;
    }
    let Some(entries) = crate::parser::array_literal_elements(value) else {
        return;
    };
    for entry in entries.iter() {
        match entry {
            ArrayElement::Value(item) if key != AJAX => {
                push_callback(item.value, callback_key(key), ctx);
            }
            ArrayElement::KeyValue(entry) if !lazy_builder && key != AJAX => {
                push_callback(entry.value, callback_key(key), ctx);
            }
            ArrayElement::KeyValue(entry)
                if key == AJAX && is_literal_key(entry.key, AJAX_CALLBACK, ctx.content) =>
            {
                push_callback(entry.value, CallbackKey::Form, ctx);
            }
            _ => {}
        }
        if lazy_builder {
            return;
        }
    }
}

/// Record what one callback names: a method of the form for `'::method'`,
/// a method of the class for `'Class::method'` or a class name joined to
/// `'::method'`, a service and a method of its class for
/// `'service:method'`, and a function for a name without a colon, each
/// method under `key`.  An array callable is read wherever it is written,
/// so only its key is recorded here.
fn push_callback(callback: &Expression<'_>, key: CallbackKey, ctx: &mut ExtractionCtx<'_>) {
    if let Expression::Binary(binary) = callback
        && binary.operator.is_concatenation()
    {
        push_joined_callback(binary.lhs, binary.rhs, key, ctx);
        return;
    }
    if let Some(elements) = crate::parser::array_literal_elements(callback) {
        let mut items = elements.iter();
        if let (Some(ArrayElement::Value(_)), Some(ArrayElement::Value(method)), None) =
            (items.next(), items.next(), items.next())
            && let Some((_, start, _)) = resolved_string_literal(method.value, ctx.content)
        {
            push_callback_site(start as u32, key, CallbackShape::ArrayCallable, ctx);
        }
        return;
    }
    let Some((value, start, end)) = resolved_string_literal(callback, ctx.content) else {
        return;
    };
    if let Some((class, method)) = value.rsplit_once("::") {
        if !is_identifier(method) || !ctx.content[..end].ends_with(method) {
            return;
        }
        let method_start = (end - method.len()) as u32;
        if class.is_empty() {
            // The form Drupal calls the method on is an instance of the
            // class the string is written in, even in a static method,
            // which has no `$this`.
            push_callback_method(
                SubjectText::owned("static".to_string()),
                false,
                DocblockMemberRef::FormCallback,
                method,
                method_start,
                ctx,
            );
            push_callback_site(method_start, key, CallbackShape::FormMethod, ctx);
            return;
        }
        // A class name in a string is a runtime name, which is fully
        // qualified whether or not it says so.  Drupal calls the method of
        // an instance of the class unless the string is a native callable,
        // which only `#value_callback` requires.
        let class = class.strip_prefix('\\').unwrap_or(class);
        if is_qualified_name(class) {
            push_callback_method(
                SubjectText::owned(format!("\\{class}")),
                false,
                DocblockMemberRef::No,
                method,
                method_start,
                ctx,
            );
            let class_end = method_start as usize - 2;
            let class_start = class_end.saturating_sub(class.len());
            let spelled = ctx.content.get(class_start..class_end) == Some(class);
            let class = spelled.then_some((class_start as u32, class_end as u32));
            push_callback_site(method_start, key, CallbackShape::ClassMethod { class }, ctx);
        }
    } else if let Some((service, method)) = value.split_once(':') {
        push_service_callback(service, method, start, end, key, ctx);
    } else {
        let name = value.strip_prefix('\\').unwrap_or(value);
        if is_qualified_name(name) {
            ctx.spans.push(SymbolSpan {
                start: start as u32,
                end: end as u32,
                kind: SymbolKind::FunctionCall {
                    name: crate::atom::atom(&format!("\\{name}")),
                    is_definition: false,
                    is_docblock_reference: false,
                    callback: Some(crate::symbol_map::CallbackOrigin::Drupal),
                },
            });
        }
    }
}

/// Record the service a `'service:method'` callback, its content running
/// from `start` to `end`, names, and the method of the service's class,
/// which the type engine finds through the container as it does for
/// `\Drupal::service('service')`.
fn push_service_callback(
    service: &str,
    method: &str,
    start: usize,
    end: usize,
    key: CallbackKey,
    ctx: &mut ExtractionCtx<'_>,
) {
    if !crate::drupal::routing::is_plain_name(service)
        || !is_identifier(method)
        || !ctx.content[start..end].starts_with(service)
        || !ctx.content[..end].ends_with(method)
    {
        return;
    }
    ctx.spans.push(SymbolSpan {
        start: start as u32,
        end: (start + service.len()) as u32,
        kind: SymbolKind::StringKey {
            kind: StringKeyKind::ServiceId,
            key: service.to_string(),
            is_write: false,
            is_optional: false,
        },
    });
    let method_start = (end - method.len()) as u32;
    push_callback_method(
        SubjectText::owned(crate::drupal::routing::service_subject(service)),
        false,
        DocblockMemberRef::No,
        method,
        method_start,
        ctx,
    );
    push_callback_site(method_start, key, CallbackShape::ServiceMethod, ctx);
}

/// Record the method `X::class . '::method'`, `static::class . '::method'`,
/// `self::class . '::method'` or `__CLASS__ . '::method'` names.  The
/// `'::method'` half is never read on its own.
fn push_joined_callback(
    class: &Expression<'_>,
    method: &Expression<'_>,
    key: CallbackKey,
    ctx: &mut ExtractionCtx<'_>,
) {
    let Some((value, _, end)) = resolved_string_literal(method, ctx.content) else {
        return;
    };
    let Some(name) = value
        .strip_prefix("::")
        .filter(|name| is_identifier(name) && ctx.content[..end].ends_with(name))
    else {
        return;
    };
    let subject = match class {
        Expression::Access(Access::ClassConstant(fetch))
            if crate::parser::is_class_fetch(fetch) =>
        {
            let span = fetch.class.span();
            SubjectText::new(
                expr_to_subject_text(fetch.class),
                span.start.offset,
                span.end.offset,
                ctx.content,
            )
        }
        Expression::MagicConstant(MagicConstant::Class(_)) => {
            SubjectText::owned("self".to_string())
        }
        _ => return,
    };
    let method_start = (end - name.len()) as u32;
    // Read as `'Class::method'`, which Drupal calls on an instance.
    push_callback_method(
        subject,
        false,
        DocblockMemberRef::No,
        name,
        method_start,
        ctx,
    );
    push_callback_site(method_start, key, CallbackShape::JoinedMethod, ctx);
}

/// Record that the method span at `start` is a callback under `key`.
fn push_callback_site(
    start: u32,
    key: CallbackKey,
    shape: CallbackShape,
    ctx: &mut ExtractionCtx<'_>,
) {
    ctx.drupal_state
        .callbacks
        .push(DrupalCallbackSite { start, key, shape });
}

/// Record the method `name`, at `start`, of `subject` that a callback
/// names, read like the method of an array callable.
fn push_callback_method(
    subject: SubjectText,
    is_static: bool,
    docblock_ref: DocblockMemberRef,
    name: &str,
    start: u32,
    ctx: &mut ExtractionCtx<'_>,
) {
    ctx.spans.push(SymbolSpan {
        start,
        end: start + name.len() as u32,
        kind: SymbolKind::MemberAccess {
            subject_text: subject,
            member_name: crate::atom::atom(name),
            is_static,
            is_method_call: true,
            docblock_ref,
            is_array_callable: true,
            is_nullsafe: false,
            usage: crate::symbol_map::PropertyUse::Read,
        },
    });
}

/// Whether `name` is a class or function name, its namespace included.
fn is_qualified_name(name: &str) -> bool {
    name.split('\\').all(is_identifier)
}
