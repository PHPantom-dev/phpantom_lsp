//! Pull a method up to the parent class.

use std::collections::BTreeMap;

use crate::common::{
    absolute_uri, apply_edits, create_test_backend, edits_for_uri, get_code_actions_at, open_php,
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
async fn open_project(files: &[(&str, &str)]) -> Project {
    let backend = create_test_backend();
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
            CodeActionResponse::CodeAction(action) if action.title.starts_with("Pull `") => {
                Some(action)
            }
            _ => None,
        })
        .collect()
    }

    fn titles(&self) -> Vec<String> {
        self.actions().into_iter().map(|a| a.title).collect()
    }

    /// The files pulling the method up changes, with their new text;
    /// `None` when it is not offered or does not resolve.
    fn pull_up(&self) -> Option<BTreeMap<String, String>> {
        let action = self.actions().into_iter().next()?;
        assert_eq!(action.kind, Some(CodeActionKind::new("refactor.move")));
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
}

const ANIMAL: &str = "<?php
namespace App;

abstract class Animal
{
    protected string $name = '';

    public function name(): string
    {
        return $this->name;
    }
}
";

const DOG: &str = "<?php
namespace App;

class Dog extends Animal
{
    public const SOUND = 'woof';

    /** @var int */
    private int $legs = 4;

    /**
     * Greets.
     */
    #[\\Deprecated]
    public function /*|*/greet(int $times): string
    {
        return str_repeat($this->name(), $times);
    }

    private function wag(): void
    {
        echo $this->legs;
    }
}
";

#[tokio::test]
async fn moves_the_method_with_its_docblock_and_attributes() {
    let project = open_project(&[("Animal.php", ANIMAL), ("Dog.php", DOG)]).await;
    assert_eq!(project.titles(), ["Pull `greet()` up to `Animal`"]);
    let after = project.pull_up().expect("an edit");
    assert_eq!(
        after["Animal.php"],
        "<?php
namespace App;

abstract class Animal
{
    protected string $name = '';

    public function name(): string
    {
        return $this->name;
    }

    /**
     * Greets.
     */
    #[\\Deprecated]
    public function greet(int $times): string
    {
        return str_repeat($this->name(), $times);
    }
}
"
    );
    assert_eq!(
        after["Dog.php"],
        "<?php
namespace App;

class Dog extends Animal
{
    public const SOUND = 'woof';

    /** @var int */
    private int $legs = 4;

    private function wag(): void
    {
        echo $this->legs;
    }
}
"
    );
}

#[tokio::test]
async fn a_private_method_becomes_protected() {
    let child = "<?php
class Base
{
}

class Child extends Base
{
    public function run(): void
    {
        $this->log();
    }

    private function /*|*/log(): void
    {
        echo 'ran';
    }
}
";
    let project = open_project(&[("a.php", child)]).await;
    let after = project.pull_up().expect("an edit");
    assert_eq!(
        after["a.php"],
        "<?php
class Base
{
    protected function log(): void
    {
        echo 'ran';
    }
}

class Child extends Base
{
    public function run(): void
    {
        $this->log();
    }
}
"
    );
}

#[tokio::test]
async fn names_are_imported_where_the_method_goes() {
    let base = "<?php\nnamespace App\\Model;\n\nclass Base\n{\n}\n";
    let item = "<?php
namespace App\\Shop;

use App\\Model\\Base;
use App\\Money\\Price;
use App\\Money\\Tax;

class Item extends Base
{
    /** @return Price */
    public function /*|*/price(Tax $tax): Price
    {
        return new Price(1);
    }
}
";
    let price = "<?php\nnamespace App\\Money;\n\nclass Price\n{\n    public function __construct(int $v) {}\n}\n";
    let tax = "<?php\nnamespace App\\Money;\n\nclass Tax\n{\n}\n";
    let project = open_project(&[
        ("Base.php", base),
        ("Item.php", item),
        ("Price.php", price),
        ("Tax.php", tax),
    ])
    .await;
    let after = project.pull_up().expect("an edit");
    assert_eq!(
        after["Base.php"],
        "<?php
namespace App\\Model;

use App\\Money\\Price;
use App\\Money\\Tax;

class Base
{
    /** @return Price */
    public function price(Tax $tax): Price
    {
        return new Price(1);
    }
}
"
    );
}

#[tokio::test]
async fn a_name_the_parent_imports_differently_is_qualified() {
    let base = "<?php
namespace App\\Model;

use App\\Legacy\\Price;

class Base
{
    public function old(): Price
    {
        return new Price();
    }
}
";
    let item = "<?php
namespace App\\Shop;

use App\\Model\\Base;
use App\\Money\\Price;

function discount(): int
{
    return 1;
}

class Item extends Base
{
    public function /*|*/price(): Price
    {
        return new Price(discount());
    }
}
";
    let project = open_project(&[("Base.php", base), ("Item.php", item)]).await;
    let after = project.pull_up().expect("an edit");
    assert!(
        after["Base.php"].contains(
            "    public function price(): \\App\\Money\\Price\n    {\n        return new \\App\\Money\\Price(\\App\\Shop\\discount());\n    }\n}\n"
        ),
        "{}",
        after["Base.php"]
    );
    assert!(
        after["Base.php"]
            .starts_with("<?php\nnamespace App\\Model;\n\nuse App\\Legacy\\Price;\n\nclass Base")
    );
}

#[tokio::test]
async fn an_identical_copy_in_a_sibling_is_removed() {
    let shape = "<?php\nclass Shape\n{\n    protected int $sides = 0;\n}\n";
    let method = |caret: &str| {
        format!(
            "    public function {caret}describe(): string\n    {{\n        return \"sides: {{$this->sides}}\";\n    }}\n"
        )
    };
    let square = format!(
        "<?php\nclass Square extends Shape\n{{\n{}}}\n",
        method(CARET)
    );
    // The same method, laid out differently.
    let triangle = "<?php\nclass Triangle extends Shape\n{\n    public function describe(): string {\n        return \"sides: {$this->sides}\";\n    }\n\n    public function corners(): int\n    {\n        return 3;\n    }\n}\n";
    let circle = "<?php\nclass Circle extends Shape\n{\n    public function describe(): string\n    {\n        return 'round';\n    }\n}\n";
    let project = open_project(&[
        ("Shape.php", shape),
        ("Square.php", &square),
        ("Triangle.php", triangle),
        ("Circle.php", circle),
    ])
    .await;
    let after = project.pull_up().expect("an edit");
    assert_eq!(
        after["Square.php"],
        "<?php\nclass Square extends Shape\n{\n}\n"
    );
    assert_eq!(
        after["Triangle.php"],
        "<?php\nclass Triangle extends Shape\n{\n    public function corners(): int\n    {\n        return 3;\n    }\n}\n"
    );
    assert!(
        !after.contains_key("Circle.php"),
        "Circle's own describe() overrides it"
    );
    assert!(
        after["Shape.php"]
            .contains("    protected int $sides = 0;\n\n    public function describe(): string\n")
    );
}

#[tokio::test]
async fn a_sibling_with_a_narrower_copy_refuses_when_resolved() {
    let base = "<?php\nclass Base\n{\n}\n";
    let child = "<?php\nclass Child extends Base\n{\n    public function /*|*/run(): void\n    {\n    }\n}\n";
    let other = "<?php\nclass Other extends Base\n{\n    private function run(): void\n    {\n        echo 1;\n    }\n}\n";
    let project = open_project(&[
        ("Base.php", base),
        ("Child.php", child),
        ("Other.php", other),
    ])
    .await;
    assert_eq!(project.titles().len(), 1);
    assert_eq!(project.pull_up(), None);
}

/// Whether the action is offered on the method under the caret, with
/// `Base` as its parent.
async fn offered(child_body: &str, base_body: &str) -> bool {
    let files = format!(
        "<?php\nclass Root\n{{\n    public function inherited(): void {{}}\n}}\n\nabstract class Base extends Root\n{{\n{base_body}\n}}\n\nclass Child extends Base\n{{\n{child_body}\n}}\n"
    );
    !open_project(&[("a.php", &files)]).await.titles().is_empty()
}

#[tokio::test]
async fn what_cannot_go_up_is_not_offered() {
    // A plain method goes up.
    assert!(
        offered(
            "    public function /*|*/run(): int\n    {\n        return 1;\n    }",
            ""
        )
        .await
    );
    // A private member of its class.
    assert!(
        !offered(
            "    private int $legs = 4;\n    public function /*|*/run(): int\n    {\n        return $this->legs;\n    }",
            ""
        )
        .await
    );
    // A member the parent does not have.
    assert!(
        !offered(
            "    protected const LEGS = 4;\n    public function /*|*/run(): int\n    {\n        return static::LEGS;\n    }",
            ""
        )
        .await
    );
    // A member the parent has is fine.
    assert!(
        offered(
            "    public function /*|*/run(): int\n    {\n        return $this->legs + self::LEGS;\n    }",
            "    protected int $legs = 4;\n    protected const LEGS = 4;"
        )
        .await
    );
    // The parent already declares it.
    assert!(
        !offered(
            "    public function /*|*/run(): void {}",
            "    public function run(): void {}"
        )
        .await
    );
    // It overrides a method further up.
    assert!(!offered("    public function /*|*/inherited(): void {}", "").await);
    // `parent` and `self` would mean another class.
    assert!(
        !offered(
            "    public function /*|*/run(): void\n    {\n        parent::inherited();\n    }",
            ""
        )
        .await
    );
    assert!(
        !offered(
            "    public function /*|*/make(): self\n    {\n        return new self();\n    }",
            ""
        )
        .await
    );
    // A promoted constructor parameter needs a property moved with it.
    assert!(
        !offered(
            "    public function /*|*/__construct(private int $n) {}",
            ""
        )
        .await
    );
    // Not on the method's body.
    assert!(
        !offered(
            "    public function run(): int\n    {\n        return /*|*/1;\n    }",
            ""
        )
        .await
    );
}

#[tokio::test]
async fn a_parent_outside_the_project_is_not_offered() {
    let child =
        "<?php\nclass Mine extends \\ArrayObject\n{\n    public function /*|*/run(): void {}\n}\n";
    assert!(open_project(&[("a.php", child)]).await.titles().is_empty());
}
