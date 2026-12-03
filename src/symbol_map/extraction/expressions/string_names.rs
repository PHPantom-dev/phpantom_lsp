//! Symbols plain PHP names in a string literal: the method of an array
//! callable (`[Foo::class, 'bar']`) or a callable string (`'Foo::bar'`),
//! and the variables `compact()` lists.

use mago_syntax::cst::sequence::TokenSeparatedSequence;

use super::*;
use crate::virtual_members::laravel::helpers::resolved_string_literal;

/// Detect an array-callable literal — `[Class::class, 'method']`,
/// `['Class', 'method']` or `[$object, 'method']` — and emit a
/// [`SymbolKind::MemberAccess`] span over the method-name string so that
/// go-to-definition, references, and rename treat it like a real
/// `Class::method` / `$object->method` reference.
///
/// This is the shape Laravel routes use for controller actions
/// (`Route::get('/', [IndexPageController::class, 'indexPage'])`), but the
/// pattern is generic PHP (event listeners, `array_map`, etc.).
///
/// Only fires for a two-element array whose second element is a plain
/// string literal and whose first element can name a receiver: a `::class`
/// constant or a class-name string (called statically), or an expression
/// with a value the type engine can resolve as a member access subject
/// (a variable, a property fetch, a call, `new`).
///
/// An array of two strings is as often data (a pair of column names) as a
/// callable, so its span is held back like a callable string's (see
/// [`try_emit_string_callable_span`]) and yields to any span a framework
/// reads into either string.
pub(super) fn try_emit_array_callable_span(
    elements: &TokenSeparatedSequence<'_, ArrayElement<'_>>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
    string_callables: &mut Vec<(SymbolSpan, (u32, u32))>,
) {
    // Exactly two positional (value) elements: `[<callee>, '<method>']`.
    let mut values = elements.iter().filter_map(|el| match el {
        ArrayElement::Value(v) => Some(v.value),
        _ => None,
    });
    let (Some(first), Some(second), None) = (values.next(), values.next(), values.next()) else {
        return;
    };
    // The whole array must have been exactly those two elements (no
    // key/value or variadic entries mixed in).
    if elements.iter().count() != 2 {
        return;
    }

    // Second element must be a plain string literal naming a method;
    // anything else (`[$a, 'some text']`) is data, not a callable.
    let Some((member_name, _, inner_end)) = resolved_string_literal(second, content) else {
        return;
    };
    if !is_identifier(member_name) || !content[..inner_end].ends_with(member_name) {
        return;
    }

    // First element determines the subject and access kind.
    let mut held_back_from = None;
    let (text, (start, end), is_static) = match first {
        // `Class::class` — static-style access on the class name.
        Expression::Access(Access::ClassConstant(cca)) => {
            if !crate::parser::is_class_fetch(cca) {
                return;
            }
            let span = cca.class.span();
            let range = (span.start.offset, span.end.offset);
            (expr_to_subject_text(cca.class), range, true)
        }
        // `'App\Mail\Mailer'` — a class named at runtime.
        Expression::Literal(Literal::String(_)) => {
            let Some((name, start, end)) = resolved_string_literal(first, content) else {
                return;
            };
            let Some(text) = class_string_subject(name) else {
                return;
            };
            held_back_from = Some(first.span().start.offset);
            (text, (start as u32, end as u32), true)
        }
        // `$this`, `$object`, `$this->mailer`, `$this->mailer()`,
        // `self::$instance`, `new Mailer()` — instance-style access on the
        // value, resolved the way the same receiver before `->` would be.
        Expression::Variable(Variable::Direct(_))
        | Expression::Access(
            Access::Property(_) | Access::NullSafeProperty(_) | Access::StaticProperty(_),
        )
        | Expression::Call(_)
        | Expression::Instantiation(_)
        | Expression::Parenthesized(_) => {
            let span = first.span();
            let range = (span.start.offset, span.end.offset);
            (expr_to_subject_text(first), range, false)
        }
        _ => return,
    };
    if text.is_empty() {
        return;
    }
    let subject_text = SubjectText::new(text, start, end, content);

    let span = array_callable_span(
        subject_text,
        member_name,
        inner_end - member_name.len(),
        is_static,
    );
    match held_back_from {
        Some(array_start) => string_callables.push((span, (array_start, inner_end as u32))),
        None => spans.push(span),
    }
}

/// Detect a callable string naming a static method — `'Class::method'`,
/// as `is_callable()`, `call_user_func()`, `array_map()` and
/// `Closure::fromCallable()` accept it — and record a span over the method
/// name, read like the method of `[Class::class, 'method']`.
///
/// The span is held back until the walk ends (see
/// [`merge_string_callable_spans`]), since the same `prefix::name` shape
/// is also how frameworks spell namespaced keys (`view('package::name')`),
/// and a span read into the string by such a framework must win.
pub(super) fn try_emit_string_callable_span(
    expr: &Expression<'_>,
    content: &str,
    string_callables: &mut Vec<(SymbolSpan, (u32, u32))>,
) {
    let Some((value, start, end)) = resolved_string_literal(expr, content) else {
        return;
    };
    let Some((class, method)) = value.split_once("::") else {
        return;
    };
    if !is_identifier(method) || !content[..end].ends_with(method) {
        return;
    }
    let Some(subject) = class_string_subject(class) else {
        return;
    };
    let method_start = end - method.len();
    // The class half is spelled as written unless an escape changed it.
    let class_end = method_start - 2;
    let subject = SubjectText::new(subject, start as u32, class_end as u32, content);
    string_callables.push((
        array_callable_span(subject, method, method_start, true),
        (start as u32, end as u32),
    ));
}

/// Add the spans held back for callables named by strings to the file's
/// `spans`, sorted by start, keeping each only where no other span reaches
/// into the strings it was read from.
pub(in crate::symbol_map::extraction) fn merge_string_callable_spans(
    spans: &mut Vec<SymbolSpan>,
    string_callables: &mut Vec<(SymbolSpan, (u32, u32))>,
) {
    if string_callables.is_empty() {
        return;
    }
    let before = spans.len();
    for (span, (start, end)) in string_callables.drain(..) {
        let first_after = spans[..before].partition_point(|s| s.start < start);
        let covers_start = first_after > 0 && spans[first_after - 1].end > start;
        let starts_inside = spans[first_after..before]
            .first()
            .is_some_and(|s| s.start < end);
        if !covers_start && !starts_inside {
            spans.push(span);
        }
    }
    if spans.len() > before {
        spans.sort_by_key(|s| s.start);
    }
}

/// The member-access subject a class named in a string stands for.  PHP
/// reads such a name as fully qualified whatever namespace the string is
/// written in, so it is returned with a leading `\`; the `self`, `static`
/// and `parent` keywords keep their meaning in a callable.
fn class_string_subject(name: &str) -> Option<String> {
    for keyword in ["self", "static", "parent"] {
        if name.eq_ignore_ascii_case(keyword) {
            return Some(keyword.to_string());
        }
    }
    let name = name.strip_prefix('\\').unwrap_or(name);
    if name.is_empty() || !name.split('\\').all(is_identifier) {
        return None;
    }
    Some(format!("\\{name}"))
}

/// The span over a method a callable names by string, starting at
/// `method_start`.
fn array_callable_span(
    subject_text: SubjectText,
    member_name: &str,
    method_start: usize,
    is_static: bool,
) -> SymbolSpan {
    SymbolSpan {
        start: method_start as u32,
        end: (method_start + member_name.len()) as u32,
        kind: SymbolKind::MemberAccess {
            subject_text,
            member_name: crate::atom::atom(member_name),
            is_static,
            is_method_call: true,
            docblock_ref: DocblockMemberRef::No,
            is_array_callable: true,
            is_nullsafe: false,
        },
    }
}

/// If `argument_list` belongs to a `compact()` call, emit one
/// [`SymbolKind::CompactVariable`] span per string-literal variable name,
/// including names inside (possibly nested) array-literal arguments.
pub(super) fn try_emit_compact_string_spans(
    argument_list: &ArgumentList<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    for arg in argument_list.arguments.iter() {
        emit_compact_name_spans(arg.value(), content, spans);
    }
}

/// Emit [`SymbolKind::CompactVariable`] spans for one `compact()` argument:
/// a string literal names a variable directly, and an array literal is
/// descended into recursively so `compact(['a', ['b']])` covers both names.
fn emit_compact_name_spans(expr: &Expression<'_>, content: &str, spans: &mut Vec<SymbolSpan>) {
    match expr {
        Expression::Literal(_) => {
            let Some((name, start, end)) = resolved_string_literal(expr, content) else {
                return;
            };
            spans.push(SymbolSpan {
                start: start as u32,
                end: end as u32,
                kind: SymbolKind::CompactVariable {
                    name: crate::atom::atom(name),
                },
            });
        }
        Expression::Array(arr) => {
            for elem in arr.elements.iter() {
                emit_compact_name_elem_spans(elem, content, spans);
            }
        }
        Expression::LegacyArray(arr) => {
            for elem in arr.elements.iter() {
                emit_compact_name_elem_spans(elem, content, spans);
            }
        }
        _ => {}
    }
}

/// Emit spans for one element of an array passed to `compact()`. Keys are
/// ignored; values are variable names or nested arrays.
fn emit_compact_name_elem_spans(
    elem: &ArrayElement<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    match elem {
        ArrayElement::KeyValue(kv) => emit_compact_name_spans(kv.value, content, spans),
        ArrayElement::Value(v) => emit_compact_name_spans(v.value, content, spans),
        ArrayElement::Variadic(s) => emit_compact_name_spans(s.value, content, spans),
        ArrayElement::Missing(_) => {}
    }
}
