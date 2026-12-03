// Ported from Phoxite (Apache-2.0)
// crates/phoxite/src/refactor/tests.rs: the selections
// `extract_variable_is_refused_where_it_would_change_the_code`,
// `extract_method_is_refused_where_control_or_variables_would_change` and
// `inline_variable_is_refused_where_the_value_would_change` list, run against
// our Extract variable, Extract function/method and Inline variable actions.
// See README.md.
//
// `/*|*/` marks the selection (two markers) or the cursor (one). A case is
// `Refused` when the action must not be offered there, `Offered` where
// Phoxite refuses only to be safe and our action keeps the behaviour (the
// comment says why), and `Skip` where we offer an action that changes the
// code's behaviour, which is a bug.

use crate::common::{
    apply_edits, create_test_backend, extract_edits, find_action_containing,
    get_code_actions_in_range, resolve_action,
};
use tower_lsp_server::gen_lsp_types::*;

enum Expect {
    Refused,
    Offered,
    Skip(&'static str),
}

const EXTRACT_VARIABLE: &[(&str, Expect)] = &[
    // Evaluated again on each iteration, or only sometimes.
    (
        "<?php\nwhile (/*|*/next($a)/*|*/) {\n}\n",
        Expect::Skip("extract variable moves an expression out of the place it is evaluated in"),
    ),
    (
        "<?php\ndo {\n} while (/*|*/next($a)/*|*/);\n",
        Expect::Skip("extract variable moves an expression out of the place it is evaluated in"),
    ),
    (
        "<?php\nfor ($i = 0; $i < /*|*/count($a)/*|*/; $i++) {\n}\n",
        Expect::Skip("extract variable moves an expression out of the place it is evaluated in"),
    ),
    (
        "<?php\nif ($a) {\n} elseif (/*|*/f($b)/*|*/) {\n}\n",
        Expect::Skip("extract variable moves an expression out of the place it is evaluated in"),
    ),
    (
        "<?php\nif ($a) echo /*|*/f($b)/*|*/;\n",
        Expect::Skip("extract variable moves an expression out of the place it is evaluated in"),
    ),
    (
        "<?php\n$f = fn($x) => /*|*/$x * 2/*|*/;\n",
        Expect::Skip("extract variable moves an expression out of the place it is evaluated in"),
    ),
    // Written to, or must stay a variable.
    (
        "<?php\n/*|*/$a['x']/*|*/ = 1;\n",
        Expect::Skip(
            "extract variable replaces a place that is written to or must stay a variable",
        ),
    ),
    (
        "<?php\n/*|*/$a['x']/*|*/['y'] = 1;\n",
        Expect::Skip(
            "extract variable replaces a place that is written to or must stay a variable",
        ),
    ),
    (
        "<?php\n/*|*/$a->b/*|*/++;\n",
        Expect::Skip(
            "extract variable replaces a place that is written to or must stay a variable",
        ),
    ),
    (
        "<?php\nif (isset(/*|*/$a['x']/*|*/)) {\n}\n",
        Expect::Skip(
            "extract variable replaces a place that is written to or must stay a variable",
        ),
    ),
    (
        "<?php\nunset(/*|*/$a['x']/*|*/);\n",
        Expect::Skip(
            "extract variable replaces a place that is written to or must stay a variable",
        ),
    ),
    (
        "<?php\necho /*|*/$a['x']/*|*/ ?? 1;\n",
        Expect::Skip(
            "extract variable replaces a place that is written to or must stay a variable",
        ),
    ),
    (
        "<?php\n$r = &/*|*/$a['x']/*|*/;\n",
        Expect::Skip(
            "extract variable replaces a place that is written to or must stay a variable",
        ),
    ),
    // Not worth it, or nowhere to declare it.
    ("<?php\necho /*|*/$a/*|*/;\n", Expect::Refused),
    ("<?php\n/*|*/f(1)/*|*/;\n", Expect::Refused),
    (
        "<?php\nclass A\n{\n    private $x = /*|*/1 + 2/*|*/;\n}\n",
        Expect::Refused,
    ),
    (
        "<?php\nfunction f($x = /*|*/1 + 2/*|*/) {\n}\n",
        Expect::Skip("extract variable moves an expression out of the place it is evaluated in"),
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
    (
        "<?php\nfunction f($x)\n{\n    /*|*/if ($x) {\n        return 1;\n    }/*|*/\n    return 2;\n}\n",
        Expect::Skip(
            "extract function types the guard's parameter with the type after the selection",
        ),
    ),
    (
        "<?php\nfunction f($x)\n{\n    if ($x) {\n        /*|*/return 1;/*|*/\n    }\n    return 2;\n}\n",
        Expect::Refused,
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
        Expect::Skip("extract function moves code whose behaviour depends on where it runs"),
    ),
    // References, scope declarations, dynamic variables.
    (
        "<?php\nfunction f($a)\n{\n    /*|*/$r = &$a;/*|*/\n    $r = 1;\n}\n",
        Expect::Skip("offered, but resolves to no edit"),
    ),
    (
        "<?php\nfunction f()\n{\n    /*|*/global $g;/*|*/\n    return $g;\n}\n",
        Expect::Skip("offered, but resolves to no edit"),
    ),
    (
        "<?php\nfunction f($n)\n{\n    /*|*/echo $$n;/*|*/\n}\n",
        Expect::Skip("extract function moves code whose behaviour depends on where it runs"),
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
        Expect::Skip("inline variable rewrites a read that has to stay a variable"),
    ),
    (
        "        $x/*|*/ = [];\n        $x[] = 1;\n        return 1;",
        Expect::Refused,
    ),
    (
        "        $x/*|*/ = 1;\n        $f = function () use ($x) {\n            return $x;\n        };\n        return $f();",
        Expect::Skip("inline variable rewrites a read that has to stay a variable"),
    ),
    (
        "        $x/*|*/ = 1;\n        return \"n $x\";",
        Expect::Offered,
    ),
    (
        "        $x/*|*/ = [1];\n        sort($x);\n        return 1;",
        Expect::Skip("inline variable rewrites a read that has to stay a variable"),
    ),
    // What the value reads changes in between.
    (
        "        $a = 1;\n        $b/*|*/ = $a;\n        $a = 2;\n        return $b;",
        Expect::Skip(
            "inline variable does not check what changes between the assignment and the read",
        ),
    ),
    // Variables the flow can't follow.
    (
        "        $x/*|*/ = 1;\n        return compact('x');",
        Expect::Refused,
    ),
    (
        "        $x/*|*/ = 1;\n        extract($items);\n        return $x;",
        Expect::Skip(
            "inline variable does not check what changes between the assignment and the read",
        ),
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

fn offered(marked: &str, titles: &[&str]) -> bool {
    let (text, range) = selection(marked);
    let backend = create_test_backend();
    let uri = "file:///test.php";
    backend.update_ast(uri, &text);
    let actions = get_code_actions_in_range(&backend, uri, &text, range);
    titles
        .iter()
        .any(|title| find_action_containing(&actions, title).is_some())
}

fn check(cases: &[(&str, Expect)], titles: &[&str], wrap: impl Fn(&str) -> String) {
    let mut failures = Vec::new();
    for (case, expect) in cases {
        let marked = wrap(case);
        let is_offered = offered(&marked, titles);
        match expect {
            Expect::Refused if is_offered => failures.push(format!("offered:\n{marked}")),
            Expect::Offered if !is_offered => failures.push(format!("not offered:\n{marked}")),
            Expect::Skip(reason) => assert!(!reason.is_empty()),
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

/// Phoxite's extract-variable cases are top-level code, where our action is
/// not offered at all, so they are run inside a function.
fn in_function(code: &str) -> String {
    let body = code.strip_prefix("<?php\n").unwrap_or(code);
    format!("<?php\nfunction t($a, $b)\n{{\n{body}}}\n")
}

#[test]
fn extract_variable_is_refused_where_it_would_change_the_code() {
    check(EXTRACT_VARIABLE, &["Extract variable"], in_function);
    // The index of an assignment target and the value of `??` are fine.
    assert_eq!(
        apply(
            &in_function("$a[/*|*/key()/*|*/] = 1;\n"),
            "Extract variable"
        )
        .as_deref(),
        Some(in_function("$key = key();\n$a[$key] = 1;\n").as_str())
    );
    assert_eq!(
        apply(
            &in_function("echo $a ?? /*|*/f(1)/*|*/;\n"),
            "Extract variable"
        )
        .as_deref(),
        Some(in_function("$f = f(1);\necho $a ?? $f;\n").as_str())
    );
}

#[test]
fn extract_function_is_refused_where_control_or_variables_would_change() {
    check(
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
}

#[test]
fn inline_variable_is_refused_where_the_value_would_change() {
    check(INLINE_VARIABLE, &["Inline variable"], method);
}
