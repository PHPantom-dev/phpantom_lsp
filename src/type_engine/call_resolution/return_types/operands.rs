//! Reading a type off the text of one operand expression.
//!
//! These helpers answer from the source text alone, without resolving
//! anything: whether an expression is a single operand, where its
//! top-level `??` / `?:` / `.` operators split it, and what a cast
//! prefix names. The parent module resolves the operands they hand back.

use crate::atom::atom;
use crate::php_type::PhpType;
use crate::text_scan::{ScanStep, scan_top_level};

/// The type a cast expression produces, or `None` when the text is not a
/// cast.
///
/// A cast names its own result whatever its operand turns out to be, which is
/// what makes it readable from the source text alone: `(string) $customer->id`
/// is a `string` without resolving the property. `(array)` promises an array
/// but says nothing about its contents, so it stays bare.
///
/// Only a cast applied to a single operand answers. A cast that is one side of
/// a larger expression (`(int) $a / 2`, `(int) $a === $b`) has the operator's
/// result type, not the cast's, so those are left to the caller's other paths
/// rather than answered wrongly.
pub(in crate::type_engine::call_resolution) fn resolve_cast_type(text: &str) -> Option<PhpType> {
    let (keyword, _) = split_cast(text)?;
    let name = match keyword.to_ascii_lowercase().as_str() {
        "string" | "binary" => "string",
        "int" | "integer" => "int",
        "float" | "double" | "real" => "float",
        "bool" | "boolean" => "bool",
        "array" => "array",
        "object" => "object",
        _ => return None,
    };
    Some(PhpType::named(atom(name)))
}

/// Split a cast applied to a single operand into its keyword and operand
/// (`(object) $row` is `("object", "$row")`), or `None` when the text is
/// not one.
pub(in crate::type_engine::call_resolution) fn split_cast(text: &str) -> Option<(&str, &str)> {
    let (keyword, operand) = text.strip_prefix('(')?.split_once(')')?;
    let operand = operand.trim();
    // A sign, a `!` or another cast binds as tightly as the cast itself.
    let signed = operand.trim_start_matches(['-', '+', '!', '~', '@']);
    (operand_is_single(signed) || resolve_cast_type(signed).is_some())
        .then(|| (keyword.trim(), operand))
}

/// The type a `??`/`?:` result carries given what each side resolved to.
///
/// Whichever side resolved when only one did is the answer, since the
/// other operand contributed nothing to know about; when both did and
/// they differ, the result could be either, so the answer is their union.
pub(super) fn join_operand_types(left: Option<PhpType>, right: Option<PhpType>) -> Option<PhpType> {
    match (left, right) {
        (Some(l), Some(r)) if l == r => Some(l),
        (Some(l), Some(r)) => Some(PhpType::union(vec![l, r])),
        (Some(l), None) => Some(l),
        (None, Some(r)) => Some(r),
        (None, None) => None,
    }
}

/// What the loosest-binding operator of an expression says of its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OperatorResult {
    /// A comparison, a logical operator, `instanceof` or `!`.
    Boolean,
    /// `<=>`.
    Spaceship,
    /// A concatenation, arithmetic, or a bitwise operator, whose result is
    /// worked out from its operands.
    FromOperands,
}

/// What the operator `text` applies last results in, or `None` when `text`
/// has no operator at its top level or one that hands on an operand's value
/// (`??`, a ternary, an assignment, a pipe).
pub(super) fn loosest_operator_result(text: &str) -> Option<OperatorResult> {
    // Ordered from the loosest binding.
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Tier {
        Logical,
        Bitwise,
        Comparison,
        Spaceship,
        Operands,
        Tight,
    }
    if text.starts_with("<<<") {
        return None;
    }
    let loosest = std::cell::Cell::new(text.starts_with('!').then_some(Tier::Tight));
    let hands_on_operand = scan_top_level(text.as_bytes(), |bytes, i| {
        let rest = &bytes[i..];
        let (tier, len) = match bytes[i] {
            b'-' if rest.starts_with(b"->") => return ScanStep::Skip(2),
            b'?' if rest.starts_with(b"?->") => return ScanStep::Skip(3),
            b'.' if rest.starts_with(b"...") => return ScanStep::Skip(3),
            b'?' => return ScanStep::Stop,
            b'=' if rest.starts_with(b"===") => (Tier::Comparison, 3),
            b'=' if rest.starts_with(b"==") => (Tier::Comparison, 2),
            b'=' => return ScanStep::Stop,
            b'!' if rest.starts_with(b"!==") => (Tier::Comparison, 3),
            b'!' if rest.starts_with(b"!=") => (Tier::Comparison, 2),
            b'<' if rest.starts_with(b"<=>") => (Tier::Spaceship, 3),
            b'<' if rest.starts_with(b"<<") => (Tier::Operands, 2),
            b'>' if rest.starts_with(b">>") => (Tier::Operands, 2),
            b'<' if matches!(rest.get(1), Some(b'=' | b'>')) => (Tier::Comparison, 2),
            b'>' if rest.starts_with(b">=") => (Tier::Comparison, 2),
            b'<' | b'>' => (Tier::Comparison, 1),
            b'|' if rest.starts_with(b"|>") => return ScanStep::Stop,
            b'|' if rest.starts_with(b"||") => (Tier::Logical, 2),
            b'&' if rest.starts_with(b"&&") => (Tier::Logical, 2),
            b'|' | b'&' | b'^' => (Tier::Bitwise, 1),
            b'.' | b'+' | b'-' | b'*' | b'/' | b'%' | b'~' => (Tier::Operands, 1),
            // A name, which one of the word operators may be.  One behind
            // `$`, `->` or `::` is a variable's or a member's.
            byte if byte.is_ascii_alphabetic() || byte == b'_' || byte >= 0x80 => {
                let len = rest
                    .iter()
                    .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_' || *b >= 0x80))
                    .unwrap_or(rest.len());
                let word = &rest[..len];
                let is_member = i > 0 && matches!(bytes[i - 1], b'$' | b'>' | b':' | b'\\');
                if is_member {
                    return ScanStep::Skip(len);
                } else if word.eq_ignore_ascii_case(b"instanceof") {
                    (Tier::Tight, len)
                } else if [&b"and"[..], b"or", b"xor"]
                    .iter()
                    .any(|operator| word.eq_ignore_ascii_case(operator))
                {
                    (Tier::Logical, len)
                } else {
                    return ScanStep::Skip(len);
                }
            }
            _ => return ScanStep::Skip(1),
        };
        if loosest.get().is_none_or(|found| tier < found) {
            loosest.set(Some(tier));
        }
        ScanStep::Skip(len)
    });
    if hands_on_operand.is_some() {
        return None;
    }
    Some(match loosest.get()? {
        Tier::Logical | Tier::Comparison | Tier::Tight => OperatorResult::Boolean,
        Tier::Spaceship => OperatorResult::Spaceship,
        Tier::Bitwise | Tier::Operands => OperatorResult::FromOperands,
    })
}

/// Whether `text` pipes a value into a callable with a top-level `|>`.
pub(in crate::type_engine::call_resolution) fn contains_top_level_pipe(text: &str) -> bool {
    scan_top_level(text.as_bytes(), |bytes, i| {
        if bytes[i..].starts_with(b"|>") {
            ScanStep::Stop
        } else {
            ScanStep::Skip(1)
        }
    })
    .is_some()
}

/// Split `text` at the first top-level null-coalescing operator (`??`).
///
/// `??` is right-associative, so splitting at the *first* one leaves the
/// rest of a `$a ?? $b ?? $c` chain in the right operand for the caller to
/// resolve the same way. The assignment form `??=` is not an expression
/// operator and is left alone.
pub(super) fn split_top_level_coalesce(text: &str) -> Option<(&str, &str)> {
    let at = scan_top_level(text.as_bytes(), |bytes, i| {
        if !bytes[i..].starts_with(b"??") {
            ScanStep::Skip(1)
        } else if bytes[i..].starts_with(b"??=") {
            ScanStep::Abort
        } else {
            ScanStep::Stop
        }
    })?;
    let left = text[..at].trim();
    let right = text[at + 2..].trim();
    (!left.is_empty() && !right.is_empty()).then_some((left, right))
}

/// Split `text` at a top-level elvis operator (`?:`), stepping over the
/// nullsafe `?->` (which is not this).
///
/// Returns the trimmed left and right operand texts, or `None` when no
/// top-level `?:` is found — including a full ternary (`$a ? $b : $c`),
/// which is left to the caller's other paths.
pub(super) fn split_top_level_elvis(text: &str) -> Option<(&str, &str)> {
    let at = scan_top_level(text.as_bytes(), |bytes, i| {
        if bytes[i] == b'?'
            && !bytes[i..].starts_with(b"?->")
            && text[i + 1..].trim_start().starts_with(':')
        {
            ScanStep::Stop
        } else {
            ScanStep::Skip(1)
        }
    })?;
    let rest = text[at + 1..].trim_start().strip_prefix(':')?;
    Some((text[..at].trim_end(), rest.trim_start()))
}

/// Whether `operand` is one expression rather than several joined by an
/// operator.
///
/// A variable, property or method chain, array index, call, or literal counts
/// as one; anything carrying a binary operator at the top level (outside its
/// own brackets, quotes and parentheses) does not. `->` and `?->` are chain
/// links, not operators.
fn operand_is_single(operand: &str) -> bool {
    if operand.is_empty() {
        return false;
    }
    scan_top_level(operand.as_bytes(), |bytes, i| match bytes[i] {
        // `->` and `?->` continue the chain, so they are stepped over
        // whole; a bare `-` or `?` is subtraction or a ternary.
        b'-' if bytes[i..].starts_with(b"->") => ScanStep::Skip(2),
        b'?' if bytes[i..].starts_with(b"?->") => ScanStep::Skip(3),
        b'-' | b'?' => ScanStep::Stop,
        b'.' | b'+' | b'*' | b'/' | b'%' | b'<' | b'>' | b'=' | b'!' | b'&' | b'|' | b'^'
        | b',' | b' ' | b'\t' | b'\n' => ScanStep::Stop,
        _ => ScanStep::Skip(1),
    })
    .is_none()
}

#[cfg(test)]
mod cast_tests {
    use super::{OperatorResult, loosest_operator_result, resolve_cast_type};

    #[test]
    fn the_loosest_operator_decides_the_result() {
        use OperatorResult::{Boolean, FromOperands, Spaceship};
        for (text, expected) in [
            ("$a . 'x' === $b", Some(Boolean)),
            ("$a + 1 > 2", Some(Boolean)),
            ("$a & 1 && $b", Some(Boolean)),
            ("$a AND $b", Some(Boolean)),
            ("$a instanceof Foo", Some(Boolean)),
            ("!$a", Some(Boolean)),
            ("!...", Some(Boolean)),
            ("$a === 1 | 2", Some(FromOperands)),
            ("!$a . 'x'", Some(FromOperands)),
            ("$a->b - 1", Some(FromOperands)),
            ("'' . ...", Some(FromOperands)),
            ("$a << 2", Some(FromOperands)),
            ("$a <=> $b", Some(Spaceship)),
            ("$a > 1 ? 2 : 3", None),
            ("$a ?? $b . 'x'", None),
            ("$a = $b . 'x'", None),
            ("$a |> trim(...)", None),
            ("$a?->and->or", None),
            ("Foo::or($a > 1)", None),
            ("...", None),
            ("<<<EOT\na > b\nEOT", None),
        ] {
            assert_eq!(loosest_operator_result(text), expected, "{text}");
        }
    }

    #[test]
    fn a_cast_applies_to_a_signed_or_cast_operand() {
        assert_eq!(cast("(string) -$n").as_deref(), Some("string"));
        assert_eq!(cast("(int) (string) $n").as_deref(), Some("int"));
        assert_eq!(cast("(string) -$n + 1"), None);
    }

    fn cast(text: &str) -> Option<String> {
        resolve_cast_type(text).map(|ty| ty.to_string())
    }

    #[test]
    fn a_cast_names_its_result_type() {
        assert_eq!(cast("(string) $value").as_deref(), Some("string"));
        assert_eq!(cast("(int)$value").as_deref(), Some("int"));
        assert_eq!(cast("(bool) $flag").as_deref(), Some("bool"));
        assert_eq!(cast("(float) $n").as_deref(), Some("float"));
        assert_eq!(cast("(array) $thing").as_deref(), Some("array"));
        assert_eq!(cast("(object) $thing").as_deref(), Some("object"));
    }

    #[test]
    fn the_aliases_php_accepts_read_the_same() {
        assert_eq!(cast("(integer) $n").as_deref(), Some("int"));
        assert_eq!(cast("(boolean) $b").as_deref(), Some("bool"));
        assert_eq!(cast("(double) $n").as_deref(), Some("float"));
        assert_eq!(cast("(binary) $s").as_deref(), Some("string"));
    }

    #[test]
    fn a_chain_or_index_operand_still_counts_as_one() {
        assert_eq!(
            cast("(string) $order->customer->id").as_deref(),
            Some("string")
        );
        assert_eq!(cast("(string) $row['name']").as_deref(), Some("string"));
        assert_eq!(cast("(string) $order?->total()").as_deref(), Some("string"));
        assert_eq!(cast("(string) $row['a b']").as_deref(), Some("string"));
    }

    #[test]
    fn a_cast_inside_a_larger_expression_is_left_alone() {
        assert_eq!(cast("(int) $a / 2"), None);
        assert_eq!(cast("(int) $a === $b"), None);
        assert_eq!(cast("(string) $a . $b"), None);
        assert_eq!(cast("(int) $a - 1"), None);
        assert_eq!(cast("(bool) $a && $b"), None);
    }

    #[test]
    fn text_that_is_not_a_cast_answers_nothing() {
        assert_eq!(cast("$value"), None);
        assert_eq!(cast("($value)"), None);
        assert_eq!(cast("(string)"), None);
        assert_eq!(cast("(new Order())->total()"), None);
        assert_eq!(cast("strlen($value)"), None);
    }
}
