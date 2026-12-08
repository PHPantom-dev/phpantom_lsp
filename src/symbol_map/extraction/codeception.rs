//! Symbol spans for Codeception's metadata attributes.
//!
//! Codeception names the methods a test is wired to by string: its data
//! provider in `#[DataProvider('rows')]`, the tests it depends on in
//! `#[Depends('testCreate')]`, and the methods a Cest runs around it or
//! prepares it with in `#[Before('login')]`, `#[After('logout')]` and
//! `#[Prepare('stubMailer')]`.  This module turns those strings into
//! references to the methods they name.
//!
//! The annotation form of the same metadata (`@dataProvider`, `@depends`,
//! `@before`, `@after`, `@prepare`) is handled in
//! [`super::super::docblock`].

use mago_span::{Position, Span};
use mago_syntax::cst::argument::PartialArgumentList;

use super::*;

/// Namespace the Codeception attributes live in.
const CODECEPTION_ATTR_NS: &str = "Codeception\\Attribute\\";
/// What importing from that namespace looks like, for the short-name guard.
const CODECEPTION_ATTR_IMPORT: &str = "use Codeception\\Attribute\\";

/// How an attribute names its methods.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TargetKind {
    /// `#[DataProvider('rows')]`: a method of the test class, or of another
    /// class written `'Fixtures::rows'`.
    DataProvider,
    /// `#[Depends('testCreate')]`: a test of the test class, or of another
    /// class written `'Tests\OtherCest:testCreate'`.
    Depends,
    /// `#[Before]`, `#[After]` and `#[Prepare]`: methods of the test class.
    Hook,
}

fn target_kind(short_name: &str) -> Option<TargetKind> {
    match short_name {
        "DataProvider" => Some(TargetKind::DataProvider),
        "Depends" => Some(TargetKind::Depends),
        "Before" | "After" | "Prepare" => Some(TargetKind::Hook),
        _ => None,
    }
}

/// Classify an attribute by name.
///
/// `class_name` is the name the attribute resolves to.  Codeception compares
/// it with its own attribute names exactly, case included, so the match is
/// exact too.  Without resolved names (`allow_short_import_heuristic`) it is
/// the name as written, and a short one is taken for Codeception's when the
/// file imports from that namespace, the check cached in `import_cache`.
fn codeception_attribute(
    class_name: &str,
    allow_short_import_heuristic: bool,
    import_cache: &mut Option<bool>,
    content: &str,
) -> Option<TargetKind> {
    let class_name = class_name.trim_start_matches('\\');
    if let Some(short) = class_name.strip_prefix(CODECEPTION_ATTR_NS) {
        return target_kind(short);
    }
    if !allow_short_import_heuristic || class_name.contains('\\') {
        return None;
    }
    let kind = target_kind(class_name)?;
    let imported = *import_cache.get_or_insert_with(|| content.contains(CODECEPTION_ATTR_IMPORT));
    imported.then_some(kind)
}

/// Emit a reference to every method `arg_list` names, if `class_name` is one
/// of Codeception's attributes that name methods.
///
/// Every argument counts: Codeception reads the attribute's arguments
/// rather than constructing it, so even the single-name `#[DataProvider]`
/// takes each one it is given.
pub(super) fn try_emit_codeception_attribute_spans(
    class_name: &str,
    allow_short_import_heuristic: bool,
    arg_list: &PartialArgumentList<'_>,
    import_cache: &mut Option<bool>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    let Some(kind) = codeception_attribute(
        class_name,
        allow_short_import_heuristic,
        import_cache,
        content,
    ) else {
        return;
    };
    for argument in arg_list.arguments.iter() {
        let Some(value) = argument.value() else {
            continue;
        };
        if let Some((text, span)) = string_literal(value, content) {
            emit_named_method(kind, text, span, spans);
        } else {
            emit_concatenated_method(kind, value, content, spans);
        }
    }
}

/// Emit the method a string names, along with the class that holds it when
/// the string names one.
///
/// A class named in the string is read as fully qualified, the way
/// Codeception hands it to reflection or compares it with a test's
/// signature.
fn emit_named_method(kind: TargetKind, text: &str, span: Span, spans: &mut Vec<SymbolSpan>) {
    let (class, method) = match kind {
        TargetKind::Hook => (None, text),
        // `'rows'`, `'::rows'` and `'Fixtures::rows'`.
        TargetKind::DataProvider => match text.split_once("::") {
            None => (None, text),
            Some(("", method)) => (None, method),
            Some((class, method)) => (Some(class), method),
        },
        // A test is named by its signature, `Tests\OtherCest:testCreate`,
        // and one of the test class itself by its bare name.  A bare name
        // that is no method of the class is still a signature, and a Cept's
        // is its file name (`#[Depends('LoginCept')]`), not a method.
        TargetKind::Depends => match text.split_once(':') {
            None if text.ends_with("Cept") => return,
            None => (None, text),
            Some((class, method)) => (Some(class), method),
        },
    };
    if !is_identifier(method) {
        return;
    }
    let method_start = span.start.offset + (text.len() - method.len()) as u32;
    let method_span = Span::new(
        span.file_id,
        Position::new(method_start),
        Position::new(method_start + method.len() as u32),
    );
    let subject = match class {
        None => SubjectText::owned("static".to_owned()),
        Some(class) => {
            if !is_qualified_identifier(class) {
                return;
            }
            let fqn = format!("\\{}", class.trim_start_matches('\\'));
            let class_start = span.start.offset;
            spans.push(class_ref_span(
                class_start,
                class_start + class.len() as u32,
                &fqn,
            ));
            SubjectText::owned(fqn)
        }
    };
    spans.push(named_method_span(
        subject,
        method,
        method_span,
        DocblockMemberRef::Codeception,
    ));
}

/// Emit the method a `Foo::class . ':testCreate'` dependency or a
/// `Foo::class . '::rows'` provider names.
///
/// `Foo::class` is an ordinary class reference the expression extractor has
/// already recorded; only the method in the string needs a span of its own.
fn emit_concatenated_method(
    kind: TargetKind,
    value: &Expression<'_>,
    content: &str,
    spans: &mut Vec<SymbolSpan>,
) {
    let separator = match kind {
        TargetKind::DataProvider => "::",
        TargetKind::Depends => ":",
        TargetKind::Hook => return,
    };
    let Expression::Binary(binary) = value else {
        return;
    };
    if !binary.operator.is_concatenation() {
        return;
    }
    let Some((class, class_span)) = class_constant(binary.lhs) else {
        return;
    };
    let Some((text, span)) = string_literal(binary.rhs, content) else {
        return;
    };
    let Some(method) = text.strip_prefix(separator) else {
        return;
    };
    if !is_identifier(method) {
        return;
    }
    let method_start = span.start.offset + separator.len() as u32;
    spans.push(named_method_span(
        SubjectText::new(
            class,
            class_span.start.offset,
            class_span.end.offset,
            content,
        ),
        method,
        Span::new(
            span.file_id,
            Position::new(method_start),
            Position::new(method_start + method.len() as u32),
        ),
        DocblockMemberRef::Codeception,
    ));
}
