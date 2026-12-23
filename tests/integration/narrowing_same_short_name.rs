//! Classes the short name of a type cannot tell apart: an assertion naming
//! a class that cannot be loaded, and two classes that share a short name.

use crate::common::{create_test_backend, hover_at, hover_text};

/// The type hover reports for the variable on the line marked `// here`,
/// one per class of a union.
fn types_at_marker(php: &str) -> Vec<String> {
    let backend = create_test_backend();
    let (line, text) = php
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("// here"))
        .expect("the source marks a line with `// here`");
    let column = text.find('$').expect("the marked line reads a variable") as u32 + 1;
    let hover = hover_at(&backend, "file:///test.php", php, line as u32, column)
        .expect("the variable hovers");

    hover_text(&hover)
        .lines()
        .filter_map(|l| l.split_once(" = ").map(|(_, ty)| ty.trim().to_string()))
        .collect()
}

/// A function body reading `$v` where `body` leaves it, beside the tagged
/// and untagged ways of checking for the class `Gone`, which does not exist.
fn after_check(body: &str) -> Vec<String> {
    types_at_marker(&format!(
        r#"<?php
class Ink {{}}

/** @phpstan-assert-if-true Gone $v */
function isGone(mixed $v): bool {{ return $v instanceof Gone; }}
/** @phpstan-assert Gone $v */
function assertGone(mixed $v): void {{}}
function checksGone(mixed $v): bool {{ return $v instanceof Gone; }}

function f(Gone|Ink $v): void {{
    {body}
}}
"#
    ))
}

#[test]
fn an_asserted_class_that_cannot_be_loaded_is_narrowed_to() {
    for body in [
        "if (isGone($v)) {\n$v; // here\n}",
        "if (checksGone($v)) {\n$v; // here\n}",
        "assertGone($v);\n$v; // here",
    ] {
        assert_eq!(after_check(body), ["Gone"], "{body}");
    }
}

#[test]
fn a_ruled_out_class_that_cannot_be_loaded_is_dropped() {
    assert_eq!(after_check("if (!isGone($v)) {\n$v; // here\n}"), ["Ink"]);
}

#[test]
fn a_join_keeps_classes_that_share_a_short_name() {
    for assignment in [
        "if ($flag) { $x = new Pen(); } else { $x = new \\Lib\\Pen(); }",
        "$x = $flag ? new Pen() : new \\Lib\\Pen();",
    ] {
        // An array holds both in one hover block, where two blocks would
        // each show the short name alone.
        let php = format!(
            r#"<?php
namespace Lib {{
    class Pen {{}}
}}

namespace App {{
    class Pen {{}}

    function f(bool $flag): void {{
        {assignment}
        $held = [$x];
        $held; // here
    }}
}}
"#
        );
        assert_eq!(
            types_at_marker(&php),
            ["array{\\App\\Pen|\\Lib\\Pen}"],
            "{assignment}"
        );
    }
}
