//! Inline call, and inline all calls and remove the declaration.

use std::collections::BTreeMap;

use crate::common::{
    absolute_uri, apply_edits, create_test_backend, create_test_backend_with_full_stubs,
    create_test_backend_with_function_stubs, edits_for_uri, get_code_actions_at, open_php,
};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const CARET: &str = "/*|*/";

fn position_of(text: &str, at: usize) -> Position {
    let before = &text[..at];
    let line = before.matches('\n').count() as u32;
    let character = before.rsplit('\n').next().unwrap().encode_utf16().count() as u32;
    Position::new(line, character)
}

struct Project {
    backend: Backend,
    files: BTreeMap<String, String>,
    open: String,
    caret: Position,
}

/// A project of `files`; the one holding the `/*|*/` caret is where the
/// actions are asked for.
async fn open_project(backend: Backend, files: &[(&str, &str)]) -> Project {
    let mut written = BTreeMap::new();
    let mut open = None;
    for (name, marked) in files {
        let text = marked.replacen(CARET, "", 1);
        if let Some(at) = marked.find(CARET) {
            open = Some((name.to_string(), position_of(&text, at)));
        }
        open_php(&backend, &absolute_uri(name), &text).await;
        written.insert(name.to_string(), text);
    }
    let (open, caret) = open.expect("a caret");
    Project {
        backend,
        files: written,
        open,
        caret,
    }
}

impl Project {
    fn actions(&self) -> Vec<CodeAction> {
        let uri = absolute_uri(&self.open);
        get_code_actions_at(
            &self.backend,
            uri.as_str(),
            &self.files[&self.open],
            self.caret.line,
            self.caret.character,
        )
        .into_iter()
        .filter_map(|action| match action {
            CodeActionResponse::CodeAction(action)
                if action.kind == Some(CodeActionKind::RefactorInline)
                    && action.title.starts_with("Inline") =>
            {
                Some(action)
            }
            _ => None,
        })
        .collect()
    }

    fn titles(&self) -> Vec<String> {
        self.actions().into_iter().map(|a| a.title).collect()
    }

    /// The files the action whose title starts with `prefix` changes, with
    /// their new text; `None` when it is not offered or does not resolve.
    fn apply(&self, prefix: &str) -> Option<BTreeMap<String, String>> {
        let action = self
            .actions()
            .into_iter()
            .find(|a| a.title.starts_with(prefix))?;
        let (resolved, _) = self.backend.resolve_code_action(action);
        let edit = resolved.edit?;
        Some(
            self.files
                .iter()
                .filter_map(|(name, text)| {
                    let edits = edits_for_uri(&edit, &absolute_uri(name));
                    (!edits.is_empty()).then(|| (name.clone(), apply_edits(text, &edits)))
                })
                .collect(),
        )
    }

    /// The open file after inlining the call under the caret.
    fn inline_call(&self) -> Option<String> {
        self.apply("Inline call to")
            .map(|mut files| files.remove(&self.open).expect("the open file changes"))
    }
}

/// The text after inlining the call under the caret in a single file.
async fn inline_one(marked: &str) -> Option<String> {
    open_project(create_test_backend(), &[("a.php", marked)])
        .await
        .inline_call()
}

fn shop(call: &str) -> String {
    format!(
        "<?php\nclass Shop\n{{\n    private int $rate = 2;\n\n    public function total(array $items): int\n    {{\n        {call}\n    }}\n\n    private function double(int $n): int\n    {{\n        return $n * $this->rate;\n    }}\n}}\n"
    )
}

#[tokio::test]
async fn a_method_whose_body_is_one_return() {
    // A stable argument is substituted.
    assert_eq!(
        inline_one(&shop("return $this->dou/*|*/ble(3) + 1;")).await,
        Some(shop("return (3 * $this->rate) + 1;"))
    );
    // Any other is assigned first.
    assert_eq!(
        inline_one(&shop("return $this->/*|*/double(count($items)) + 1;")).await,
        Some(shop(
            "$n = count($items);\n        return ($n * $this->rate) + 1;"
        ))
    );
}

#[tokio::test]
async fn static_methods_and_other_receivers() {
    let statics = "<?php\nfinal class Money\n{\n    public static function cents(int $v): int\n    {\n        return $v * 100;\n    }\n\n    public function f(Money $m): int\n    {\n        return self::/*|*/cents(2) + $m->cents(3);\n    }\n}\n";
    assert_eq!(
        inline_one(statics).await.as_deref(),
        Some(
            statics
                .replace(
                    "self::/*|*/cents(2) + $m->cents(3)",
                    "(2 * 100) + $m->cents(3)"
                )
                .as_str()
        )
    );
    let other = statics.replace(
        "self::/*|*/cents(2) + $m->cents(3)",
        "self::cents(2) + $m->ce/*|*/nts(3)",
    );
    assert_eq!(
        inline_one(&other).await.as_deref(),
        Some(
            statics
                .replace(
                    "self::/*|*/cents(2) + $m->cents(3)",
                    "self::cents(2) + (3 * 100)"
                )
                .as_str()
        )
    );
}

#[tokio::test]
async fn this_becomes_the_receiver() {
    let class = |call: &str| {
        format!(
            "<?php\nfinal class Point\n{{\n    public int $x = 1;\n\n    public function shifted(int $by): int\n    {{\n        return $this->x + $by;\n    }}\n\n    public function sum(Point $other): int\n    {{\n        return {call};\n    }}\n}}\n"
        )
    };
    assert_eq!(
        inline_one(&class("$other->shif/*|*/ted(2)")).await,
        Some(class("$other->x + 2"))
    );

    // From another class, only through public members.
    let private = "<?php\nfinal class A\n{\n    private int $r = 1;\n\n    public function v(): int\n    {\n        return $this->r;\n    }\n}\n\nfinal class C\n{\n    public function w(A $a): int\n    {\n        return $a->/*|*/v();\n    }\n}\n";
    assert_eq!(inline_one(private).await, None);
    let public = private.replace("private int $r", "public int $r");
    assert_eq!(
        inline_one(&public).await,
        Some(public.replace("return $a->/*|*/v();", "return $a->r;"))
    );
}

#[tokio::test]
async fn a_function_into_a_statement() {
    let greet = "<?php\nfunction greet(string $name): string\n{\n    $message = 'Hello ' . $name;\n    $message .= '!';\n    return $message;\n}\n\n";
    // Statements before the return; a local the caller also uses is renamed.
    assert_eq!(
        inline_one(&format!(
            "{greet}function run(): void\n{{\n    $message = 'x';\n    $out = /*|*/greet('Ann');\n    echo $message, $out;\n}}\n"
        ))
        .await,
        Some(format!(
            "{greet}function run(): void\n{{\n    $message = 'x';\n    $message1 = 'Hello ' . 'Ann';\n    $message1 .= '!';\n    $out = $message1;\n    echo $message, $out;\n}}\n"
        ))
    );
    assert_eq!(
        inline_one(&format!(
            "{greet}function run(string $who): string\n{{\n    return gr/*|*/eet($who);\n}}\n"
        ))
        .await,
        Some(format!(
            "{greet}function run(string $who): string\n{{\n    $message = 'Hello ' . $who;\n    $message .= '!';\n    return $message;\n}}\n"
        ))
    );

    // A body without a value, as a statement; a last bare `return;` goes.
    let log = "<?php\nfunction log_it(string $m): void\n{\n    if ($m === '') {\n        echo '-';\n    }\n    echo $m, PHP_EOL;\n    return;\n}\n\n";
    assert_eq!(
        inline_one(&format!(
            "{log}function run($x): void\n{{\n    /*|*/log_it($x);\n    echo 1;\n}}\n"
        ))
        .await,
        Some(format!(
            "{log}function run($x): void\n{{\n    if ($x === '') {{\n        echo '-';\n    }}\n    echo $x, PHP_EOL;\n    echo 1;\n}}\n"
        ))
    );
}

#[tokio::test]
async fn defaults_named_arguments_and_unused_arguments() {
    let scale = "<?php\nfunction scale(int $v, int $by = 2, $unused = null): int\n{\n    return $v * $by;\n}\n";
    assert_eq!(
        inline_one(&format!("{scale}$r = /*|*/scale(by: 3, v: 5);\n")).await,
        Some(format!("{scale}$r = 5 * 3;\n"))
    );
    assert_eq!(
        inline_one(&format!("{scale}$s = /*|*/scale(4);\n")).await,
        Some(format!("{scale}$s = 4 * 2;\n"))
    );
    // An unused argument still runs.
    assert_eq!(
        inline_one(&format!("{scale}$t = /*|*/scale(4, 1, print('x'));\n")).await,
        Some(format!("{scale}print('x');\n$t = 4 * 1;\n"))
    );
    // A call statement whose value isn't needed.
    assert_eq!(
        inline_one(&format!("{scale}/*|*/scale(1);\necho 2;\n")).await,
        Some(format!("{scale}echo 2;\n"))
    );
}

#[tokio::test]
async fn names_are_qualified_for_another_namespace() {
    let util = "<?php\nnamespace App\\Util;\n\nuse App\\Model\\Item;\n\nfunction make(int $n): Item\n{\n    return new Item(strlen('a') + $n);\n}\n";
    let item = "<?php\nnamespace App\\Model;\n\nclass Item\n{\n    public function __construct(public int $n) {}\n}\n";
    let caller = "<?php\nnamespace App;\n\n$x = Util\\/*|*/make(1);\n";
    let project = open_project(
        create_test_backend_with_function_stubs(),
        &[
            ("Util.php", util),
            ("Item.php", item),
            ("caller.php", caller),
        ],
    )
    .await;
    assert_eq!(
        project.inline_call().as_deref(),
        Some("<?php\nnamespace App;\n\n$x = new \\App\\Model\\Item(strlen('a') + 1);\n")
    );
}

#[tokio::test]
async fn calls_inside_closures() {
    let greet =
        "<?php\nfunction greet(string $name): string\n{\n    return 'Hello ' . $name;\n}\n\n";
    assert_eq!(
        inline_one(&format!(
            "{greet}$f = function (string $who) {{\n    echo gr/*|*/eet($who);\n}};\n"
        ))
        .await,
        Some(format!(
            "{greet}$f = function (string $who) {{\n    echo 'Hello ' . $who;\n}};\n"
        ))
    );
}

#[tokio::test]
async fn inline_all_calls_and_remove_the_function() {
    let util = "<?php\nnamespace App;\n\n/**\n * Twice.\n */\nfunction twice(int $n): int\n{\n    return $n * 2;\n}\n\necho twice(1);\n";
    let other = "<?php\nnamespace App;\n\n$x = twice(5) + 1;\n";
    let caller = "<?php\nnamespace App;\n\n$y = twi/*|*/ce(3);\n";
    let project = open_project(
        create_test_backend(),
        &[("util.php", util), ("Other.php", other), ("a.php", caller)],
    )
    .await;
    assert_eq!(
        project.titles(),
        [
            "Inline call to `twice()`",
            "Inline all calls to `twice()` and remove the function"
        ]
    );
    let changed = project.apply("Inline all calls").expect("it resolves");
    assert_eq!(
        changed,
        BTreeMap::from([
            (
                "Other.php".to_string(),
                "<?php\nnamespace App;\n\n$x = (5 * 2) + 1;\n".to_string()
            ),
            (
                "a.php".to_string(),
                "<?php\nnamespace App;\n\n$y = 3 * 2;\n".to_string()
            ),
            (
                "util.php".to_string(),
                "<?php\nnamespace App;\n\necho 1 * 2;\n".to_string()
            ),
        ])
    );
}

#[tokio::test]
async fn inline_all_calls_and_remove_the_method() {
    let class = "<?php\nclass Shop\n{\n    public function total(int $a): int\n    {\n        return $this->double($a) + $this->double(1);\n    }\n\n    private function dou/*|*/ble(int $n): int\n    {\n        return $n * 2;\n    }\n}\n";
    let project = open_project(create_test_backend(), &[("a.php", class)]).await;
    assert_eq!(
        project.titles(),
        ["Inline all calls to `double()` and remove the method"]
    );
    assert_eq!(
        project
            .apply("Inline all calls")
            .and_then(|mut files| files.remove("a.php"))
            .as_deref(),
        Some(
            "<?php\nclass Shop\n{\n    public function total(int $a): int\n    {\n        return ($a * 2) + (1 * 2);\n    }\n}\n"
        )
    );
}

#[tokio::test]
async fn inline_all_is_refused_when_a_call_cannot_be_inlined() {
    let refused = [
        // A call that can't be inlined.
        "<?php\nfunction f($n)\n{\n    if ($n) {\n        return 1;\n    }\n    return 2;\n}\n$a = /*|*/f(1);\n",
        // An overriding method.
        "<?php\nclass A\n{\n    public function v()\n    {\n        return 1;\n    }\n}\n\nfinal class B extends A\n{\n    public function v()\n    {\n        return 2;\n    }\n\n    public function w()\n    {\n        return $this->/*|*/v();\n    }\n}\n",
    ];
    for marked in refused {
        let project = open_project(create_test_backend(), &[("a.php", marked)]).await;
        assert_eq!(project.apply("Inline all calls"), None, "{marked}");
    }

    // Never called.
    let unused = "<?php\nfunction unused/*|*/_one($n)\n{\n    return $n;\n}\n";
    let project = open_project(create_test_backend(), &[("a.php", unused)]).await;
    assert_eq!(project.apply("Inline all calls"), None);
}

#[tokio::test]
async fn refused_where_behaviour_would_change() {
    let refused = [
        // Recursion, early returns, generators, static variables, func_get_args().
        "<?php\nfunction f($n)\n{\n    return f($n - 1);\n}\necho /*|*/f(1);\n",
        "<?php\nfunction f($n)\n{\n    if ($n) {\n        return 1;\n    }\n    return 2;\n}\n$a = /*|*/f(1);\n",
        "<?php\nfunction f()\n{\n    yield 1;\n}\n$a = /*|*/f();\n",
        "<?php\nfunction f()\n{\n    static $n = 0;\n    return ++$n;\n}\n$a = /*|*/f();\n",
        "<?php\nfunction f()\n{\n    return func_get_args();\n}\n$a = /*|*/f(1);\n",
        // Statements before the value, or no value, where an expression is needed.
        "<?php\nfunction f($n)\n{\n    $m = $n + 1;\n    return $m;\n}\necho /*|*/f(1);\n",
        "<?php\nfunction f($n)\n{\n    echo $n;\n}\n$a = /*|*/f(1);\n",
        // By-reference and variadic parameters, spread, extra and missing arguments.
        "<?php\nfunction f(&$n)\n{\n    return $n;\n}\n$a = /*|*/f($b);\n",
        "<?php\nfunction f(...$n)\n{\n    return $n;\n}\n$a = /*|*/f(1, 2);\n",
        "<?php\nfunction f($n)\n{\n    return $n;\n}\n$a = /*|*/f(...[1]);\n",
        "<?php\nfunction f($n)\n{\n    return $n;\n}\n$a = /*|*/f(1, 2);\n",
        "<?php\nfunction f($n)\n{\n    return $n;\n}\n$a = /*|*/f();\n",
        // `static::`.
        "<?php\nfinal class A\n{\n    public static function v()\n    {\n        return static::class;\n    }\n\n    public function w()\n    {\n        return self::/*|*/v();\n    }\n}\n",
        // Overridden methods, receivers that run code, nullsafe calls,
        // interface methods.
        "<?php\nclass A\n{\n    public function v()\n    {\n        return 1;\n    }\n\n    public function w()\n    {\n        return $this->/*|*/v();\n    }\n}\n\nclass B extends A\n{\n    public function v()\n    {\n        return 2;\n    }\n}\n",
        "<?php\nfinal class A\n{\n    public function v()\n    {\n        return 1;\n    }\n\n    public function me(): A\n    {\n        return $this;\n    }\n\n    public function w()\n    {\n        return $this->me()->/*|*/v();\n    }\n}\n",
        "<?php\nfinal class A\n{\n    public function v()\n    {\n        return 1;\n    }\n\n    public function w(?A $a)\n    {\n        return $a?->/*|*/v();\n    }\n}\n",
        "<?php\ninterface I\n{\n    public function v();\n}\n\nfunction g(I $i)\n{\n    return $i->/*|*/v();\n}\n",
    ];
    for marked in refused {
        assert_eq!(inline_one(marked).await, None, "{marked}");
    }
}

#[tokio::test]
async fn a_parameter_passed_by_reference_is_copied_first() {
    let text = "<?php\nfunction sorted(array $items): array\n{\n    sort($items);\n    return $items;\n}\n\nfunction run(array $list): array\n{\n    $out = /*|*/sorted($list);\n    return $out;\n}\n";
    let project = open_project(create_test_backend_with_full_stubs(), &[("a.php", text)]).await;
    assert_eq!(
        project.inline_call().as_deref(),
        Some(
            "<?php\nfunction sorted(array $items): array\n{\n    sort($items);\n    return $items;\n}\n\nfunction run(array $list): array\n{\n    $items = $list;\n    sort($items);\n    $out = $items;\n    return $out;\n}\n"
        )
    );
}

#[tokio::test]
async fn interpolated_parameters_take_only_a_variable() {
    let hello = "<?php\nfunction hello(string $name): string\n{\n    return \"Hi $name\";\n}\n\n";
    assert_eq!(
        inline_one(&format!(
            "{hello}function run(string $who): string\n{{\n    return /*|*/hello($who);\n}}\n"
        ))
        .await,
        Some(format!(
            "{hello}function run(string $who): string\n{{\n    return \"Hi $who\";\n}}\n"
        ))
    );
    assert_eq!(
        inline_one(&format!(
            "{hello}function run(): string\n{{\n    return /*|*/hello('Ann');\n}}\n"
        ))
        .await,
        Some(format!(
            "{hello}function run(): string\n{{\n    $name = 'Ann';\n    return \"Hi $name\";\n}}\n"
        ))
    );
}

#[tokio::test]
async fn an_argument_is_not_assigned_ahead_of_a_call_that_may_not_run() {
    let twice = "<?php\nfunction twice(int $n): int\n{\n    return $n + $n;\n}\n\n";
    assert_eq!(
        inline_one(&format!("{twice}function run(bool $go): bool\n{{\n    return $go && /*|*/twice(rand()) > 1;\n}}\n")).await,
        None
    );
    assert_eq!(
        inline_one(&format!(
            "{twice}function run(): int\n{{\n    return /*|*/twice(rand());\n}}\n"
        ))
        .await,
        Some(format!(
            "{twice}function run(): int\n{{\n    $n = rand();\n    return $n + $n;\n}}\n"
        ))
    );
}

#[tokio::test]
async fn this_in_a_closure_stays_with_this() {
    let class = "<?php\nfinal class A\n{\n    public int $x = 1;\n\n    public function f(): \\Closure\n    {\n        return function () {\n            return $this->x;\n        };\n    }\n\n    public function g(A $other): \\Closure\n    {\n        return CALL;\n    }\n}\n";
    assert_eq!(
        inline_one(&class.replace("CALL", "$other->/*|*/f()")).await,
        None
    );
    assert_eq!(
        inline_one(&class.replace("CALL", "$this->/*|*/f()")).await,
        Some(class.replace(
            "CALL",
            "function () {\n            return $this->x;\n        }"
        ))
    );
}
