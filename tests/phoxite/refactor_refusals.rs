// Ported from Phoxite (Apache-2.0)
// crates/phoxite/src/refactor/tests.rs: the selections
// `extract_variable_is_refused_where_it_would_change_the_code`,
// `extract_method_is_refused_where_control_or_variables_would_change` and
// `inline_variable_is_refused_where_the_value_would_change` list, run against
// our Extract variable, Extract function/method and Inline variable actions.
// See README.md.
//
// `/*|*/` marks the selection (two markers) or the cursor (one). A case is
// `Refused` when the action must not be offered there, and `Offered` where
// Phoxite refuses only to be safe and our action keeps the behaviour (the
// comment says why).

use crate::common::{
    apply_edits, create_test_backend, create_test_backend_with_full_stubs, extract_edits,
    find_action_containing, get_code_actions_in_range, resolve_action,
};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

enum Expect {
    Refused,
    Offered,
}

const EXTRACT_VARIABLE: &[(&str, Expect)] = &[
    // Evaluated again on each iteration, or only sometimes.
    ("<?php\nwhile (/*|*/next($a)/*|*/) {\n}\n", Expect::Refused),
    (
        "<?php\ndo {\n} while (/*|*/next($a)/*|*/);\n",
        Expect::Refused,
    ),
    (
        "<?php\nfor ($i = 0; $i < /*|*/count($a)/*|*/; $i++) {\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nif ($a) {\n} elseif (/*|*/f($b)/*|*/) {\n}\n",
        Expect::Refused,
    ),
    ("<?php\nif ($a) echo /*|*/f($b)/*|*/;\n", Expect::Refused),
    ("<?php\n$f = fn($x) => /*|*/$x * 2/*|*/;\n", Expect::Refused),
    // Written to, or must stay a variable.
    ("<?php\n/*|*/$a['x']/*|*/ = 1;\n", Expect::Refused),
    ("<?php\n/*|*/$a['x']/*|*/['y'] = 1;\n", Expect::Refused),
    ("<?php\n/*|*/$a->b/*|*/++;\n", Expect::Refused),
    (
        "<?php\nif (isset(/*|*/$a['x']/*|*/)) {\n}\n",
        Expect::Refused,
    ),
    ("<?php\nunset(/*|*/$a['x']/*|*/);\n", Expect::Refused),
    ("<?php\necho /*|*/$a['x']/*|*/ ?? 1;\n", Expect::Refused),
    ("<?php\n$r = &/*|*/$a['x']/*|*/;\n", Expect::Refused),
    // Not worth it, or nowhere to declare it.
    ("<?php\necho /*|*/$a/*|*/;\n", Expect::Refused),
    ("<?php\n/*|*/f(1)/*|*/;\n", Expect::Refused),
    (
        "<?php\nclass A\n{\n    private $x = /*|*/1 + 2/*|*/;\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($x = /*|*/1 + 2/*|*/) {\n}\n",
        Expect::Refused,
    ),
    ("<?php\nstatic $x = /*|*/1 + 2/*|*/;\n", Expect::Refused),
    // Not an expression.
    ("<?php\necho /*|*/1 + /*|*/2;\n", Expect::Refused),
    ("<?php\n/*|*/$a = 1; $b = 2;/*|*/\n", Expect::Refused),
    // Syntax errors.
    // The syntax error stays as it was, with the extracted value in it.
    ("<?php\necho /*|*/f(1)/*|*/ +;\n", Expect::Offered),
];

const EXTRACT_FUNCTION: &[(&str, Expect)] = &[
    // Early returns, jumps out of the selection, generators.
    // The early return becomes a guard whose parameter takes `$x` as it
    // enters the `if`.
    (
        "<?php\nfunction f($x)\n{\n    /*|*/if ($x) {\n        return 1;\n    }/*|*/\n    return 2;\n}\n",
        Expect::Offered,
    ),
    // A selection ending in `return` is replaced by `return f…();`, which
    // returns from the same branch.
    (
        "<?php\nfunction f($x)\n{\n    if ($x) {\n        /*|*/return 1;/*|*/\n    }\n    return 2;\n}\n",
        Expect::Offered,
    ),
    (
        "<?php\nfunction f($a)\n{\n    foreach ($a as $v) {\n        /*|*/if ($v) {\n            break;\n        }/*|*/\n    }\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($a)\n{\n    foreach ($a as $v) {\n        /*|*/foreach ($v as $w) {\n            continue 2;\n        }/*|*/\n    }\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($a)\n{\n    /*|*/yield $a;/*|*/\n}\n",
        Expect::Refused,
    ),
    // References, scope declarations, dynamic variables.
    (
        "<?php\nfunction f($a)\n{\n    /*|*/$r = &$a;/*|*/\n    $r = 1;\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f()\n{\n    /*|*/global $g;/*|*/\n    return $g;\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($n)\n{\n    /*|*/echo $$n;/*|*/\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($n)\n{\n    extract($n);\n    /*|*/echo $a;/*|*/\n}\n",
        Expect::Offered,
    ),
    // A result that might not exist.
    (
        "<?php\nfunction f($c)\n{\n    /*|*/if ($c) {\n        $z = 1;\n    }/*|*/\n    echo $z;\n}\n",
        Expect::Offered,
    ),
    // Not whole statements or one expression; nothing selected.
    (
        "<?php\nfunction f($a)\n{\n    /*|*/$b = 1;\n    $c/*|*/ = 2;\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($a)\n{\n    echo /*|*/$a/*|*/ + 1;\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($a)\n{\n    echo /*|*/$a + 1;\n}\n",
        Expect::Refused,
    ),
    // Expressions that write.
    (
        "<?php\nfunction f($a)\n{\n    echo /*|*/($a = 1) + 2/*|*/;\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($a)\n{\n    echo /*|*/$a++ + 2/*|*/;\n}\n",
        Expect::Refused,
    ),
    // Inside anonymous classes, defaults (closures: see
    // `extract_from_closures_and_arrow_functions`).
    (
        "<?php\n$o = new class {\n    public function f($a) {\n        /*|*/echo $a;/*|*/\n    }\n};\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($a = /*|*/1 + 2/*|*/) {\n}\n",
        Expect::Refused,
    ),
    // Declarations.
    (
        "<?php\nfunction f()\n{\n    /*|*/function g() {}/*|*/\n}\n",
        Expect::Offered,
    ),
    // Syntax errors.
    (
        "<?php\nfunction f($a)\n{\n    /*|*/echo $a;/*|*/\n    echo +;\n}\n",
        Expect::Offered,
    ),
];

const INLINE_VARIABLE: &[(&str, Expect)] = &[
    // A call read twice, later than the next statement, in a loop or a branch.
    (
        "        $c/*|*/ = count($items);\n        echo $c;\n        return $c;",
        Expect::Refused,
    ),
    (
        "        $c/*|*/ = count($items);\n        echo 1;\n        return $c;",
        Expect::Offered,
    ),
    (
        "        $c/*|*/ = count($items);\n        foreach ($items as $i) {\n            echo $c;\n        }\n        return 1;",
        Expect::Offered,
    ),
    (
        "        $c/*|*/ = count($items);\n        if ($items) {\n            echo $c;\n        }\n        return 1;",
        Expect::Offered,
    ),
    (
        "        $c/*|*/ = count($items);\n        return $items && $c;",
        Expect::Offered,
    ),
    // Written again, a parameter, read before or undefined.
    (
        "        $x/*|*/ = 1;\n        $x += 2;\n        return $x;",
        Expect::Refused,
    ),
    (
        "        $x/*|*/ = 1;\n        $x++;\n        return $x;",
        Expect::Refused,
    ),
    (
        "        foreach ($items as $x) {\n        }\n        $x/*|*/ = 1;\n        return $x;",
        Expect::Offered,
    ),
    ("        return count($it/*|*/ems);", Expect::Refused),
    (
        "        if ($cart) {\n            $x = 1;\n        }\n        return $x/*|*/;",
        Expect::Refused,
    ),
    // A read that must stay a variable.
    (
        "        $x/*|*/ = 1;\n        return isset($x) ? 1 : 0;",
        Expect::Refused,
    ),
    (
        "        $x/*|*/ = [];\n        $x[] = 1;\n        return 1;",
        Expect::Refused,
    ),
    (
        "        $x/*|*/ = 1;\n        $f = function () use ($x) {\n            return $x;\n        };\n        return $f();",
        Expect::Refused,
    ),
    (
        "        $x/*|*/ = 1;\n        return \"n $x\";",
        Expect::Offered,
    ),
    (
        "        $x/*|*/ = [1];\n        sort($x);\n        return 1;",
        Expect::Refused,
    ),
    // What the value reads changes in between.
    (
        "        $a = 1;\n        $b/*|*/ = $a;\n        $a = 2;\n        return $b;",
        Expect::Refused,
    ),
    // Variables the flow can't follow.
    (
        "        $x/*|*/ = 1;\n        return compact('x');",
        Expect::Refused,
    ),
    (
        "        $x/*|*/ = 1;\n        extract($items);\n        return $x;",
        Expect::Refused,
    ),
    // Not assigned by a statement of its own; never read; `$this`.
    ("        return ($x/*|*/ = 1) + $x;", Expect::Refused),
    ("        $x/*|*/ = 1;\n        return 0;", Expect::Refused),
    ("        return $th/*|*/is;", Expect::Refused),
];

/// `marked` without its markers, and the range they mark.
fn selection(marked: &str) -> (String, Range) {
    let position = |text: &str, offset: usize| {
        let before = &text[..offset];
        let line = before.matches('\n').count() as u32;
        let character = before.rsplit('\n').next().unwrap_or("").chars().count() as u32;
        Position::new(line, character)
    };
    let first = marked.find("/*|*/").expect("a marker");
    let rest = &marked[first + 5..];
    match rest.find("/*|*/") {
        Some(second) => {
            let text = format!(
                "{}{}{}",
                &marked[..first],
                &rest[..second],
                &rest[second + 5..]
            );
            let range = Range::new(position(&text, first), position(&text, first + second));
            (text, range)
        }
        None => {
            let text = format!("{}{}", &marked[..first], rest);
            let at = position(&text, first);
            (text, Range::new(at, at))
        }
    }
}

/// The text after applying the action whose title starts with `title` at
/// the marked selection, or `None` when it is not offered.
fn apply(marked: &str, title: &str) -> Option<String> {
    let (text, range) = selection(marked);
    let backend = create_test_backend();
    let uri = "file:///test.php";
    backend.update_ast(uri, &text);
    let actions = get_code_actions_in_range(&backend, uri, &text, range);
    let action = find_action_containing(&actions, title)?;
    let resolved = resolve_action(&backend, uri, &text, action);
    Some(apply_edits(&text, &extract_edits(&resolved)))
}

fn offered(backend: &Backend, marked: &str, titles: &[&str]) -> bool {
    let (text, range) = selection(marked);
    let uri = "file:///test.php";
    backend.update_ast(uri, &text);
    let actions = get_code_actions_in_range(backend, uri, &text, range);
    titles
        .iter()
        .any(|title| find_action_containing(&actions, title).is_some())
}

/// Check each case against `backend`, which is reused across the cases so
/// a stub-backed one is built once.
fn check(
    backend: &Backend,
    cases: &[(&str, Expect)],
    titles: &[&str],
    wrap: impl Fn(&str) -> String,
) {
    let mut failures = Vec::new();
    for (case, expect) in cases {
        let marked = wrap(case);
        let is_offered = offered(backend, &marked, titles);
        match expect {
            Expect::Refused if is_offered => failures.push(format!("offered:\n{marked}")),
            Expect::Offered if !is_offered => failures.push(format!("not offered:\n{marked}")),
            _ => {}
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The method body Phoxite's inline-variable cases are written into.
fn method(body: &str) -> String {
    format!(
        "<?php\nclass Shop\n{{\n    public function total(Cart $cart, array $items): int\n    {{\n{body}\n    }}\n}}\n"
    )
}

#[test]
fn extract_variable_is_refused_where_it_would_change_the_code() {
    check(
        &create_test_backend(),
        EXTRACT_VARIABLE,
        &["Extract variable"],
        str::to_string,
    );
    // The index of an assignment target and the value of `??` are fine.
    assert_eq!(
        apply("<?php\n$a[/*|*/key()/*|*/] = 1;\n", "Extract variable").as_deref(),
        Some("<?php\n$key = key();\n$a[$key] = 1;\n")
    );
    assert_eq!(
        apply("<?php\necho $a ?? /*|*/f(1)/*|*/;\n", "Extract variable").as_deref(),
        Some("<?php\n$f = f(1);\necho $a ?? $f;\n")
    );
}

#[test]
fn extract_function_is_refused_where_control_or_variables_would_change() {
    check(
        &create_test_backend(),
        EXTRACT_FUNCTION,
        &["Extract function", "Extract method"],
        str::to_string,
    );
    // A `break` inside a loop that is selected whole is fine.
    let found = apply(
        "<?php\nfunction f($a)\n{\n    /*|*/foreach ($a as $v) {\n        if ($v) {\n            break;\n        }\n    }/*|*/\n}\n",
        "Extract function",
    )
    .expect("offered");
    assert!(found.contains("($a);\n"), "{found}");
    let found = apply(
        "<?php\nfunction f($x)\n{\n    if ($x) {\n        /*|*/return 1;/*|*/\n    }\n    return 2;\n}\n",
        "Extract function",
    )
    .expect("offered");
    assert!(
        found.contains("    if ($x) {\n        return getFResult();\n"),
        "{found}"
    );
}

#[test]
fn inline_variable_is_refused_where_the_value_would_change() {
    // `sort()` takes its argument by reference, which only its stub says.
    check(
        &create_test_backend_with_full_stubs(),
        INLINE_VARIABLE,
        &["Inline variable"],
        method,
    );
}
