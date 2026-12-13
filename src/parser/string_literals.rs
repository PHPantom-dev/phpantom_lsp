//! Reading PHP string literals off the AST: the text between the quotes
//! with its byte offsets, or the decoded runtime value.

use mago_syntax::cst::*;

/// The first argument of a call, when it is a plain string literal.
#[cfg(feature = "laravel")]
pub(crate) fn first_string_arg<'c>(args: &ArgumentList<'_>, content: &'c str) -> Option<&'c str> {
    args.arguments
        .iter()
        .next()
        .and_then(|a| extract_string_literal(a.value(), content))
        .map(|(value, _, _)| value)
}

#[cfg(any(feature = "laravel", feature = "symfony", feature = "yii"))]
/// Extract the raw string value and inner byte offsets from a PHP string
/// literal expression.  Returns `(value, inner_start, inner_end)` where
/// `content[inner_start..inner_end]` is the string content without quotes.
pub(crate) fn extract_string_literal<'c>(
    expr: &Expression<'_>,
    content: &'c str,
) -> Option<(&'c str, usize, usize)> {
    extract_string_literal_including_empty(expr, content).filter(|(value, _, _)| !value.is_empty())
}

#[cfg(any(feature = "laravel", feature = "symfony", feature = "yii"))]
/// Extract a literal and its inner offsets when an empty string is meaningful,
/// such as a resource name or an explicit override of a route-name prefix.
pub(crate) fn extract_string_literal_including_empty<'c>(
    expr: &Expression<'_>,
    content: &'c str,
) -> Option<(&'c str, usize, usize)> {
    let Expression::Literal(literal::Literal::String(s)) = expr else {
        return None;
    };
    let start =
        s.span.start.offset as usize + 1 + usize::from(matches!(s.raw.first(), Some(b'b' | b'B')));
    let end = s.span.end.offset as usize - 1;
    Some((content.get(start..end)?, start, end))
}

/// [`extract_string_literal`], but the text returned is the literal's
/// decoded runtime value (`'it\'s'` → `it's`) rather than the raw source
/// between the quotes. The span offsets still cover the source text.
pub(crate) fn resolved_string_literal<'arena>(
    expr: &Expression<'arena>,
    content: &str,
) -> Option<(&'arena str, usize, usize)> {
    resolved_string_literal_including_empty(expr, content).filter(|(_, start, end)| start < end)
}

/// A decoded literal and its source offsets, retaining meaningful empty values.
pub(crate) fn resolved_string_literal_including_empty<'arena>(
    expr: &Expression<'arena>,
    content: &str,
) -> Option<(&'arena str, usize, usize)> {
    let Expression::Literal(literal::Literal::String(s)) = expr else {
        return None;
    };
    let start =
        s.span.start.offset as usize + 1 + usize::from(matches!(s.raw.first(), Some(b'b' | b'B')));
    let end = s.span.end.offset as usize - 1;
    if start > end || end > content.len() {
        return None;
    }
    let value = s.value.and_then(crate::atom::literal_bytes_to_str)?;
    Some((value, start, end))
}

/// [`extract_string_literal`] in the shape a span-emitting caller wants:
/// the literal's content and the offset it starts at, as a `u32`.
#[cfg(feature = "laravel")]
pub(crate) fn string_literal_at<'c>(
    expr: &Expression<'_>,
    content: &'c str,
) -> Option<(&'c str, u32)> {
    string_literal_at_range(expr, content).map(|(text, start, _)| (text, start))
}

#[cfg(any(feature = "laravel", feature = "symfony"))]
/// [`string_literal_at`], with the offset the content ends at as well.
pub(crate) fn string_literal_at_range<'c>(
    expr: &Expression<'_>,
    content: &'c str,
) -> Option<(&'c str, u32, u32)> {
    extract_string_literal(expr, content).map(|(text, start, end)| (text, start as u32, end as u32))
}
