//! Remove parameter: the parameter leaves every declaration in the
//! hierarchy, and its argument every call.

use std::collections::BTreeMap;

use crate::common::{
    absolute_uri, apply_edits, create_test_backend, create_test_backend_with_full_stubs,
    edits_for_uri, open_php,
};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const CARET: &str = "/*|*/";

struct Project {
    backend: Backend,
    files: BTreeMap<String, String>,
    open: String,
    caret: Position,
}

fn position_of(text: &str, at: usize) -> Position {
    let before = &text[..at];
    let line = before.matches('\n').count() as u32;
    let character = before.rsplit('\n').next().unwrap().encode_utf16().count() as u32;
    Position::new(line, character)
}

/// A project of `files`; the one holding the `/*|*/` caret is where the
/// actions are asked for.
async fn open_project(files: &[(&str, &str)]) -> Project {
    project_on(create_test_backend(), files).await
}

async fn project_on(backend: Backend, files: &[(&str, &str)]) -> Project {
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
    fn actions(&self, diagnostics: Vec<Diagnostic>) -> Vec<CodeAction> {
        let uri = absolute_uri(&self.open);
        let params = CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range: Range::new(self.caret, self.caret),
            context: CodeActionContext {
                diagnostics,
                only: None,
                trigger_kind: None,
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        self.backend
            .handle_code_action(uri.as_str(), &self.files[&self.open], &params)
            .into_iter()
            .filter_map(|action| match action {
                CodeActionResponse::CodeAction(action)
                    if action.title.starts_with("Remove parameter") =>
                {
                    Some(action)
                }
                _ => None,
            })
            .collect()
    }

    fn titles(&self) -> Vec<String> {
        self.actions(Vec::new())
            .into_iter()
            .map(|action| action.title)
            .collect()
    }

    /// The resolved edit of the action titled `title`, if it resolves.
    fn resolve(&self, title: &str) -> Option<WorkspaceEdit> {
        let action = self
            .actions(Vec::new())
            .into_iter()
            .find(|action| action.title == title)
            .unwrap_or_else(|| panic!("no action {title:?} in {:?}", self.titles()));
        let (resolved, _) = self.backend.resolve_code_action(action);
        resolved.edit
    }

    /// The files `title` changes, with their new text.
    fn apply(&self, title: &str) -> BTreeMap<String, String> {
        let edit = self.resolve(title).expect("the action resolves to an edit");
        self.files
            .iter()
            .filter_map(|(name, text)| {
                let edits = edits_for_uri(&edit, &absolute_uri(name));
                (!edits.is_empty()).then(|| (name.clone(), apply_edits(text, &edits)))
            })
            .collect()
    }
}

#[tokio::test]
async fn offered_on_a_parameter_the_body_does_not_read() {
    let text = "<?php\nfunction sum(int $a, int $b = 0): int\n{\n    return $a;\n}\n";
    let marked = |at: &str| text.replacen(at, &format!("{CARET}{at}"), 1);
    for (at, offered) in [
        ("$b =", vec!["Remove parameter `$b`"]),
        ("$a,", vec![]),
        ("sum(", vec![]),
        ("return", vec![]),
    ] {
        let project = open_project(&[("a.php", &marked(at))]).await;
        assert_eq!(project.titles(), offered, "{at}");
    }
}

#[tokio::test]
async fn the_quick_fix_of_an_unused_parameter() {
    let text = "<?php\nfunction greet(string $name, bool /*|*/$loud)\n{\n    return $name;\n}\n";
    let project = open_project(&[("a.php", text)]).await;
    let diagnostic = Diagnostic {
        range: Range::new(Position::new(1, 34), Position::new(1, 39)),
        severity: Some(DiagnosticSeverity::Hint),
        code: Some(Code::String("unused_parameter".to_string())),
        message: Message::String("Unused parameter $loud".to_string()),
        ..Default::default()
    };
    let actions = project.actions(vec![diagnostic.clone()]);
    let [action] = actions.as_slice() else {
        panic!("{actions:?}");
    };
    assert_eq!(action.kind, Some(CodeActionKind::QuickFix));
    assert_eq!(action.is_preferred, Some(true));
    assert_eq!(action.diagnostics.as_deref(), Some(&[diagnostic][..]));

    // Without the diagnostic it is a refactoring.
    let actions = project.actions(Vec::new());
    assert_eq!(actions[0].kind, Some(CodeActionKind::RefactorRewrite));
}

#[tokio::test]
async fn the_argument_goes_from_every_call() {
    let util = "<?php\nnamespace App;\n\n/**\n * @param string $text the text\n * @param string $before what goes first\n *   when it is set\n * @param string $after what goes last\n */\nfunction wrap($text, /*|*/$before = '<', $after = '>')\n{\n    return $text . $after;\n}\n";
    let main = "<?php\nnamespace App;\n\nuse function App\\wrap;\n\necho wrap('a');\necho wrap('a', '[');\necho wrap('a', '[', ']');\necho \\App\\wrap('a', before: '[', after: ']');\necho wrap(\n    'a',\n    '[',\n);\n";
    let project = open_project(&[("util.php", util), ("main.php", main)]).await;
    let changed = project.apply("Remove parameter `$before`");
    assert_eq!(
        changed["util.php"],
        "<?php\nnamespace App;\n\n/**\n * @param string $text the text\n * @param string $after what goes last\n */\nfunction wrap($text, $after = '>')\n{\n    return $text . $after;\n}\n"
    );
    assert_eq!(
        changed["main.php"],
        "<?php\nnamespace App;\n\nuse function App\\wrap;\n\necho wrap('a');\necho wrap('a');\necho wrap('a', ']');\necho \\App\\wrap('a', after: ']');\necho wrap(\n    'a',\n);\n"
    );
}

#[tokio::test]
async fn a_variadic_parameter_takes_all_its_arguments() {
    let text = "<?php\nfunction log_all(string $level, string /*|*/...$messages)\n{\n    return $level;\n}\nlog_all('info', 'a', 'b');\nlog_all('warn');\n";
    let project = open_project(&[("a.php", text)]).await;
    let changed = project.apply("Remove parameter `$messages`");
    assert_eq!(
        changed["a.php"],
        "<?php\nfunction log_all(string $level)\n{\n    return $level;\n}\nlog_all('info');\nlog_all('warn');\n"
    );
}

#[tokio::test]
async fn the_whole_hierarchy_and_calls_through_it_change() {
    let shape = "<?php\nnamespace App;\n\ninterface Shape\n{\n    public function scale(float $factor, bool $round = false): float;\n}\n";
    let circle = "<?php\nnamespace App;\n\nclass Circle implements Shape\n{\n    /**\n     * @param float $factor\n     * @param bool $round\n     */\n    public function scale(float $factor, bool $round = false): float\n    {\n        return $factor * 2;\n    }\n}\n";
    let big = "<?php\nnamespace App;\n\nclass Big extends Circle\n{\n    public function scale(float $factor, bool $round = false, int $extra = 0): float\n    {\n        return parent::scale($factor) + $extra;\n    }\n}\n";
    let main = "<?php\nnamespace App;\n\nfunction run(Shape $s, Big $b): float\n{\n    return $s->scale(2.0, /*|*/true) + $b->scale(3.0, false, 5);\n}\n";
    let project = open_project(&[
        ("Shape.php", shape),
        ("Circle.php", circle),
        ("Big.php", big),
        ("main.php", main),
    ])
    .await;
    let changed = project.apply("Remove parameter `$round`");
    assert_eq!(
        changed["Shape.php"],
        "<?php\nnamespace App;\n\ninterface Shape\n{\n    public function scale(float $factor): float;\n}\n"
    );
    assert_eq!(
        changed["Circle.php"],
        "<?php\nnamespace App;\n\nclass Circle implements Shape\n{\n    /**\n     * @param float $factor\n     */\n    public function scale(float $factor): float\n    {\n        return $factor * 2;\n    }\n}\n"
    );
    assert_eq!(
        changed["Big.php"],
        "<?php\nnamespace App;\n\nclass Big extends Circle\n{\n    public function scale(float $factor, int $extra = 0): float\n    {\n        return parent::scale($factor) + $extra;\n    }\n}\n"
    );
    assert_eq!(
        changed["main.php"],
        "<?php\nnamespace App;\n\nfunction run(Shape $s, Big $b): float\n{\n    return $s->scale(2.0) + $b->scale(3.0, 5);\n}\n"
    );
}

#[tokio::test]
async fn starting_from_an_override_changes_its_parent_too() {
    let text = "<?php\nclass Base\n{\n    public function take(int $a, int $b): int\n    {\n        return $a;\n    }\n}\nclass Child extends Base\n{\n    public function take(int $a, int /*|*/$b): int\n    {\n        return $a * 2;\n    }\n}\n(new Base())->take(1, 2);\n(new Child())->take(3, 4);\n";
    let project = open_project(&[("a.php", text)]).await;
    let changed = project.apply("Remove parameter `$b`");
    assert_eq!(
        changed["a.php"],
        "<?php\nclass Base\n{\n    public function take(int $a): int\n    {\n        return $a;\n    }\n}\nclass Child extends Base\n{\n    public function take(int $a): int\n    {\n        return $a * 2;\n    }\n}\n(new Base())->take(1);\n(new Child())->take(3);\n"
    );
}

#[tokio::test]
async fn an_override_that_reads_the_parameter_refuses() {
    let text = "<?php\nclass Base\n{\n    public function take(int $a, int /*|*/$b): int\n    {\n        return $a;\n    }\n}\nclass Child extends Base\n{\n    public function take(int $a, int $b): int\n    {\n        return $a + $b;\n    }\n}\n";
    let project = open_project(&[("a.php", text)]).await;
    assert!(project.resolve("Remove parameter `$b`").is_none());
}

#[tokio::test]
async fn constructors_change_at_new_self_static_and_parent_calls() {
    let text = "<?php\nclass Money\n{\n    public function __construct(public readonly int $amount, string /*|*/$currency = 'EUR')\n    {\n    }\n\n    public static function of(int $amount): static\n    {\n        return new static($amount, 'EUR');\n    }\n\n    public function copy(): self\n    {\n        return new self(1, 'USD');\n    }\n}\nclass Priced extends Money\n{\n    public function __construct(string $label)\n    {\n        parent::__construct(1, 'DKK');\n    }\n}\nclass Other\n{\n    public function __construct(int $a, int $b)\n    {\n    }\n\n    public function make(): self\n    {\n        return new self(1, 2);\n    }\n}\n$a = new Money(1, 'USD');\n$b = new Priced('x');\n$c = new Money(2);\n";
    let project = open_project(&[("a.php", text)]).await;
    let changed = project.apply("Remove parameter `$currency`");
    let a = &changed["a.php"];
    assert!(
        a.contains("__construct(public readonly int $amount)"),
        "{a}"
    );
    assert!(a.contains("return new static($amount);"), "{a}");
    assert!(a.contains("return new self(1);"), "{a}");
    assert!(a.contains("parent::__construct(1);"), "{a}");
    assert!(a.contains("return new self(1, 2);"), "{a}");
    assert!(
        a.ends_with("$a = new Money(1);\n$b = new Priced('x');\n$c = new Money(2);\n"),
        "{a}"
    );
}

#[tokio::test]
async fn a_promoted_parameter_is_a_property() {
    let text = "<?php\nclass Point\n{\n    public function __construct(public readonly int /*|*/$x)\n    {\n    }\n}\n";
    let project = open_project(&[("a.php", text)]).await;
    assert!(project.titles().is_empty());
}

#[tokio::test]
async fn offered_on_a_call_argument() {
    let util = "<?php\nfunction pair($a, $b)\n{\n    return [$a];\n}\n";
    let main = "<?php\npair(1, /*|*/2);\npair(3, b: 4);\n";
    let project = open_project(&[("util.php", util), ("main.php", main)]).await;
    assert_eq!(project.titles(), ["Remove parameter `$b`"]);
    let changed = project.apply("Remove parameter `$b`");
    assert_eq!(
        changed["util.php"],
        "<?php\nfunction pair($a)\n{\n    return [$a];\n}\n"
    );
    assert_eq!(changed["main.php"], "<?php\npair(1);\npair(3);\n");
}

#[tokio::test]
async fn recursive_calls_change_with_the_declaration() {
    let text = "<?php\nfunction countdown(int $n, int /*|*/$unused = 1): int\n{\n    return $n > 0 ? countdown($n - 1, 1) : 0;\n}\ncountdown(3, 1);\n";
    let project = open_project(&[("a.php", text)]).await;
    let changed = project.apply("Remove parameter `$unused`");
    assert_eq!(
        changed["a.php"],
        "<?php\nfunction countdown(int $n): int\n{\n    return $n > 0 ? countdown($n - 1) : 0;\n}\ncountdown(3);\n"
    );
}

#[tokio::test]
async fn a_call_that_unpacks_before_it_is_left_alone() {
    let text = "<?php\nfunction sum(int $a, int /*|*/$b = 0)\n{\n    return $a;\n}\nsum(1, 2);\nsum(...[1, 2]);\n";
    let project = open_project(&[("a.php", text)]).await;
    let changed = project.apply("Remove parameter `$b`");
    assert!(
        changed["a.php"].ends_with("sum(1);\nsum(...[1, 2]);\n"),
        "{}",
        changed["a.php"]
    );
}

#[tokio::test]
async fn an_argument_with_side_effects_needs_review() {
    let text =
        "<?php\nfunction run(int $a, int /*|*/$b = 0)\n{\n    return 1;\n}\nrun(1, compute());\n";
    let project = open_project(&[("a.php", text)]).await;
    // This client cannot show an edit for review, so nothing happens.
    assert!(project.resolve("Remove parameter `$b`").is_none());

    let text = "<?php\nfunction run(int $a, int /*|*/$b = 0)\n{\n    return 1;\n}\nrun(1, $b);\n";
    let project = open_project(&[("a.php", text)]).await;
    let changed = project.apply("Remove parameter `$b`");
    assert!(
        changed["a.php"].ends_with("run(1);\n"),
        "{}",
        changed["a.php"]
    );
}

#[tokio::test]
async fn an_editor_with_change_annotations_reviews_a_risky_removal() {
    use tower_lsp_server::LanguageServer;

    let backend = create_test_backend();
    backend
        .initialize(InitializeParams {
            capabilities: ClientCapabilities {
                workspace: Some(WorkspaceClientCapabilities {
                    workspace_edit: Some(WorkspaceEditClientCapabilities {
                        document_changes: Some(true),
                        change_annotation_support: Some(ChangeAnnotationsSupportOptions {
                            groups_on_label: None,
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            },
            ..Default::default()
        })
        .await
        .expect("initialize should succeed");
    let text =
        "<?php\nfunction run(int $a, int /*|*/$b = 0)\n{\n    return 1;\n}\nrun(1, compute());\n";
    let project = project_on(backend, &[("a.php", text)]).await;
    let edit = project
        .resolve("Remove parameter `$b`")
        .expect("the removal is offered for review");
    let annotation = edit
        .change_annotations
        .as_ref()
        .and_then(|annotations| annotations.values().next())
        .expect("the edit carries a change annotation");
    assert_eq!(annotation.needs_confirmation, Some(true));
    let changed = apply_edits(
        &project.files["a.php"],
        &edits_for_uri(&edit, &absolute_uri("a.php")),
    );
    assert!(changed.ends_with("run(1);\n"), "{changed}");
}

#[tokio::test]
async fn an_override_of_a_built_in_method_is_not_changed() {
    let text = "<?php\nclass Bag implements ArrayAccess\n{\n    public function offsetExists(mixed /*|*/$offset): bool\n    {\n        return false;\n    }\n}\n";
    let project = project_on(create_test_backend_with_full_stubs(), &[("a.php", text)]).await;
    // The built-in interface is not part of the project.  This client
    // resolves every action up front, so the refused one is not listed.
    assert!(project.titles().is_empty(), "{:?}", project.titles());

    let own = text.replace(" implements ArrayAccess", "");
    let project = project_on(create_test_backend_with_full_stubs(), &[("a.php", &own)]).await;
    assert_eq!(project.titles(), ["Remove parameter `$offset`"]);
}
