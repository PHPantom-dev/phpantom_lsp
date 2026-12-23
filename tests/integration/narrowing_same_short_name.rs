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

#[test]
fn a_join_keeps_a_global_class_beside_a_namespaced_one() {
    for (global, namespaced) in [
        ("new \\Pen()", "new \\App\\Pen()"),
        ("new GlobalPen()", "new Pen()"),
    ] {
        for (first, second) in [(global, namespaced), (namespaced, global)] {
            for assignment in [
                format!("if ($flag) {{ $x = {first}; }} else {{ $x = {second}; }}"),
                format!("$x = $flag ? {first} : {second};"),
            ] {
                let php = format!(
                    r#"<?php
namespace {{
    class Pen {{}}
}}

namespace App {{
    class Pen {{}}
}}

namespace App\Other {{
    use App\Pen;
    use Pen as GlobalPen;

    function f(bool $flag): void {{
        {assignment}
        $held = [$x];
        $held; // here
    }}
}}
"#
                );
                let types = types_at_marker(&php);
                assert!(
                    types == ["array{\\Pen|\\App\\Pen}"] || types == ["array{\\App\\Pen|\\Pen}"],
                    "{assignment}: {types:?}"
                );
            }
        }
    }
}

#[test]
fn a_set_hook_restating_the_property_hint_takes_its_docblock_type() {
    for (hint, expected) in [
        ("LibBox", "Box<Ink>"),
        ("\\Lib\\Box", "Box<Ink>"),
        // Another class, whose values the property's docblock says nothing of.
        ("\\Box", "Box"),
    ] {
        let php = format!(
            r#"<?php
namespace {{
    class Box {{}}
}}

namespace Lib {{
    class Ink {{}}
    /** @template T */
    class Box {{}}
}}

namespace App {{
    use Lib\Box as LibBox;

    class Drawer {{
        /** @var LibBox<\Lib\Ink> */
        public LibBox $box {{
            set ({hint} $value) {{
                $value; // here
            }}
        }}
    }}
}}
"#
        );
        assert_eq!(types_at_marker(&php), [expected], "{hint}");
    }
}
