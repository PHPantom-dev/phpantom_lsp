//! Reading a type off the text of one operand expression.
//!
//! These helpers answer from the source text alone, without resolving
//! anything: whether an expression is a single operand, where its
//! top-level `??` / `?:` / `.` operators split it, and what a cast
//! prefix names. The parent module resolves the operands they hand back.

use crate::atom::atom;
use crate::php_type::PhpType;
use crate::text_scan::{
    ScanStep, find_matching_forward, scan_top_level, split_top_level_arrow, split_top_level_commas,
};
use crate::type_engine::type_ops::const_fold::strip_wrapping_parens;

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

/// Whether `text` is an expression an operator or a cast gives the value of,
/// be it one it makes or an operand it hands on (`??`, a ternary, a
/// `match`), or one that stands for the object of an anonymous class.
pub(crate) fn is_operator_text(text: &str) -> bool {
    loosest_operator_result(text).is_some()
        || resolve_cast_type(text).is_some()
        || is_branching_text(text)
        || crate::type_engine::subject_expr::anonymous_class_name(text).is_some()
}

/// Whether `text` is a `??`, a ternary or a `match`, whose value is that of
/// one of its operands.
pub(in crate::type_engine) fn is_branching_text(text: &str) -> bool {
    split_top_level_ternary(text).is_some()
        || split_top_level_coalesce(text).is_some()
        || is_match_text(text)
}

/// Whether `text` branches on a condition that narrows what its operands
/// read: a full ternary or a `match`.
pub(in crate::type_engine::call_resolution) fn condition_narrows_branches(text: &str) -> bool {
    split_top_level_ternary(text).is_some_and(|ternary| ternary.then.is_some())
        || is_match_text(text)
}

/// Whether `text` is a `match` and nothing else.
pub(in crate::type_engine::call_resolution) fn is_match_text(text: &str) -> bool {
    match_body(text).is_some()
}

/// The arms between the braces of the `match` that `text` is.
fn match_body(text: &str) -> Option<&str> {
    let text = text.trim();
    let keyword = "match".len();
    if !text.get(..keyword)?.eq_ignore_ascii_case("match") {
        return None;
    }
    let subject = text[keyword..].trim_start();
    if !subject.starts_with('(') {
        return None;
    }
    let close = find_matching_forward(subject, 0, b'(', b')')?;
    let body = subject[close + 1..].trim_start();
    (body.starts_with('{') && find_matching_forward(body, 0, b'{', b'}') == Some(body.len() - 1))
        .then(|| &body[1..body.len() - 1])
}

/// The value of each arm of the `match` that `text` is.
fn match_arm_values(text: &str) -> Option<Vec<&str>> {
    // The commas between the conditions of one arm split it too, and only
    // what holds the last of them has the arrow.
    Some(
        split_top_level_commas(match_body(text)?)
            .into_iter()
            .filter_map(|arm| Some(split_top_level_arrow(arm)?.1.trim()))
            .collect(),
    )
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

/// What one operand of a `??`, a ternary or a `match` contributes to the result.
enum Operand {
    Type(PhpType),
    /// It never hands on a value: `throw`, `exit`, or a value the operator
    /// skips (the `null` left of a `??`).
    Nothing,
}

/// The type of the `??`, ternary (`$a ? $b : $c`, `$a ?: $b`) or `match` that
/// `text` is, with `resolve` typing its operands: the union of the values it can
/// hand on.
///
/// `None` when `text` is no such expression, and `Some(None)` when it is one
/// with an operand nothing can type. The operands that can be typed are not
/// the answer then, since the value may as well be the other one.
pub(in crate::type_engine) fn branch_expression_type(
    text: &str,
    resolve: &dyn Fn(&str) -> Option<PhpType>,
) -> Option<Option<PhpType>> {
    let operand = |term: &str| {
        let term = strip_wrapping_parens(term);
        if yields_no_value(term) {
            Some(Operand::Nothing)
        } else {
            resolve(term).map(Operand::Type)
        }
    };
    // What is left of an operand's type once `keep` has dropped the values
    // the operator does not hand on.
    let kept = |term: &str, keep: fn(PhpType) -> Option<PhpType>| {
        operand(term).map(|value| match value {
            Operand::Type(ty) => keep(ty).map_or(Operand::Nothing, Operand::Type),
            Operand::Nothing => Operand::Nothing,
        })
    };
    // A ternary binds looser than `??`: `$a ?? $b ?: $c` is
    // `($a ?? $b) ?: $c`.
    let operands = if let Some(ternary) = split_top_level_ternary(text) {
        let left = match ternary.then {
            Some(then) => operand(then),
            None => kept(ternary.condition, |ty| ty.truthy_type()),
        };
        vec![left, operand(ternary.otherwise)]
    } else if let Some((left, right)) = split_top_level_coalesce(text) {
        let not_null = |ty: PhpType| {
            if ty.is_null() {
                None
            } else {
                Some(ty.non_null_type().unwrap_or(ty))
            }
        };
        vec![kept(left, not_null), operand(right)]
    } else {
        match_arm_values(text)?.into_iter().map(operand).collect()
    };
    Some(join_operands(operands))
}

/// The union of what `operands` contribute, or `None` when nothing can type
/// one of them or none hands on a value.
fn join_operands(operands: Vec<Option<Operand>>) -> Option<PhpType> {
    let mut types = Vec::with_capacity(operands.len());
    for operand in operands {
        if let Operand::Type(ty) = operand? {
            types.push(ty);
        }
    }
    if types.len() <= 1 {
        return types.pop();
    }
    let mut members: Vec<PhpType> = Vec::new();
    for member in types.iter().flat_map(|ty| ty.union_members()) {
        if !members.contains(member) {
            members.push(member.clone());
        }
    }
    Some(if members.len() == 1 {
        members.swap_remove(0)
    } else {
        PhpType::union(members)
    })
}

/// Whether the expression `text` leaves instead of producing a value.
fn yields_no_value(text: &str) -> bool {
    let word = text
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map_or(text, |end| &text[..end]);
    ["throw", "exit", "die"]
        .iter()
        .any(|keyword| word.eq_ignore_ascii_case(keyword))
}

/// What the loosest-binding operator of an expression says of its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OperatorResult {
    /// A comparison, a logical operator, `instanceof`, `!`, `isset()` or
    /// `empty()`.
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
                } else if [&b"instanceof"[..], b"isset", b"empty"]
                    .iter()
                    .any(|operator| word.eq_ignore_ascii_case(operator))
                {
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
fn split_top_level_coalesce(text: &str) -> Option<(&str, &str)> {
    if !text.contains("??") || text.trim_start().starts_with("<<<") {
        return None;
    }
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

/// The operands of a ternary, as [`split_top_level_ternary`] finds them.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::type_engine) struct TernaryText<'t> {
    pub condition: &'t str,
    /// `None` for the short form (`$a ?: $b`), which hands on the condition.
    pub then: Option<&'t str>,
    pub otherwise: &'t str,
}

/// Split `text` at its first top-level ternary operator, full or short.
///
/// The nullsafe `?->` and `??` are not one. A `?` inside the then operand
/// takes the next `:` for itself.
pub(in crate::type_engine) fn split_top_level_ternary(text: &str) -> Option<TernaryText<'_>> {
    // A heredoc's body is not code.
    if !text.contains('?') || text.trim_start().starts_with("<<<") {
        return None;
    }
    let at = scan_top_level(text.as_bytes(), |bytes, i| match bytes[i] {
        b'?' if bytes[i..].starts_with(b"?->") => ScanStep::Skip(3),
        b'?' if bytes[i..].starts_with(b"??") => ScanStep::Skip(2),
        b'?' => ScanStep::Stop,
        _ => ScanStep::Skip(1),
    })?;
    let rest = &text[at + 1..];
    let nested = std::cell::Cell::new(0u32);
    let colon = scan_top_level(rest.as_bytes(), |bytes, i| match bytes[i] {
        b':' if bytes[i..].starts_with(b"::") => ScanStep::Skip(2),
        b':' if nested.get() == 0 => ScanStep::Stop,
        b':' => {
            nested.set(nested.get() - 1);
            ScanStep::Skip(1)
        }
        b'?' if bytes[i..].starts_with(b"?->") => ScanStep::Skip(3),
        b'?' if bytes[i..].starts_with(b"??") => ScanStep::Skip(2),
        b'?' => {
            nested.set(nested.get() + 1);
            ScanStep::Skip(1)
        }
        _ => ScanStep::Skip(1),
    })?;
    let condition = text[..at].trim();
    let then = rest[..colon].trim();
    let otherwise = rest[colon + 1..].trim();
    (!condition.is_empty() && !otherwise.is_empty()).then_some(TernaryText {
        condition,
        then: (!then.is_empty()).then_some(then),
        otherwise,
    })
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
    use super::{
        OperatorResult, TernaryText, branch_expression_type, loosest_operator_result,
        resolve_cast_type, split_top_level_ternary,
    };
    use crate::php_type::PhpType;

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
            ("isset($a->b)", Some(Boolean)),
            ("$a->isset($b)", None),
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
    fn a_ternary_splits_at_its_own_colon() {
        for (text, expected) in [
            ("$a ? $b : $c", Some(("$a", Some("$b"), "$c"))),
            ("$a ?: $b", Some(("$a", None, "$b"))),
            ("$a ?? $b ?: $c", Some(("$a ?? $b", None, "$c"))),
            (
                "$a?->b ? A::C : B::C",
                Some(("$a?->b", Some("A::C"), "B::C")),
            ),
            ("$a ? $b ?: 1 : 2", Some(("$a", Some("$b ?: 1"), "2"))),
            (
                "$a ? '?:' : f($b ? 1 : 2)",
                Some(("$a", Some("'?:'"), "f($b ? 1 : 2)")),
            ),
            ("$a ?? $b", None),
            ("f($a ? 1 : 2)", None),
            ("$a?->b", None),
        ] {
            let expected = expected.map(|(condition, then, otherwise)| TernaryText {
                condition,
                then,
                otherwise,
            });
            assert_eq!(split_top_level_ternary(text), expected, "{text}");
        }
    }

    #[test]
    fn a_branch_expression_is_what_it_can_hand_on() {
        fn resolve(term: &str) -> Option<PhpType> {
            match term {
                "$n" => Some(PhpType::nullable(PhpType::int())),
                "$s" => Some(PhpType::string()),
                "null" => Some(PhpType::null()),
                _ => branch_expression_type(term, &resolve)?,
            }
        }
        let typed = |text: &str| {
            branch_expression_type(text, &resolve).map(|ty| ty.map(|ty| ty.to_string()))
        };
        let known = |ty: &str| Some(Some(ty.to_string()));
        assert_eq!(typed("$n ?? $s"), known("int|string"));
        assert_eq!(typed("$n ?? throw new E()"), known("int"));
        assert_eq!(typed("null ?? $s"), known("string"));
        assert_eq!(typed("$n ?: $n ?? $s"), known("int|string"));
        assert_eq!(typed("$x ? $s : ($s)"), known("string"));
        assert_eq!(typed("$x ? $s : exit"), known("string"));
        assert_eq!(typed("$x ?? null"), Some(None));
        assert_eq!(typed("$x ? null : $y"), Some(None));
        assert_eq!(
            typed("match ($x) { 1, 2 => $s, 3 => throw new E(), default => $n }"),
            known("string|?int")
        );
        assert_eq!(typed("match ($x) { 1 => $s, default => $y }"), Some(None));
        assert_eq!(typed("match ($x) { 1 => $s }->foo()"), None);
        assert_eq!(typed("$s"), None);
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
