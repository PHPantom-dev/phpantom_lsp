//! Members read through a global constant that holds an object, with the
//! constant, the class and the reader each in a namespace of their own, and
//! classes of the same short names beside the reader.

use crate::common::{complete_labels_at, create_test_backend_with_stubs, message_text};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::Uri;

const CLASSES: &str = r#"<?php
namespace Acme\Conf;
/** @template T */
final class Settings {
    public readonly string $name;
    /** @param T $value */
    public function __construct(public int $timeout = 10, public mixed $value = null) {}
    /** @return T */
    public function value(): mixed { return $this->value; }
}
class Node {
    public ?Node $next = null;
    public int $depth = 0;
    public function advance(): void { $this->next = null; }
}
enum Level: int {
    case Low = 1;
    const FIRST = self::Low;
    public function label(): string { return ''; }
}
"#;

const CONSTANTS: &str = r#"<?php
namespace Acme\Defs;
use Acme\Conf\{Level, Node, Settings};
const DEFAULTS = new Settings(5, new Node());
const NODE = new Node();
const LEVEL = Level::Low;
const FIRST = Level::FIRST;
const ALIAS = DEFAULTS;
const LEVELS = [Level::Low];
const CYCLE_A = [CYCLE_B];
const CYCLE_B = new Settings(CYCLE_A);
define('DEFINED', new Settings());
define('Settings', Level::Low);
"#;

/// The reader's own `Settings` and `Level` must not stand in for the
/// classes the declaring file imported.
const READER: &str = r#"<?php
namespace Acme\App;
use Acme\Defs;
use const Acme\Defs\{ALIAS, CYCLE_A, CYCLE_B, DEFAULTS, FIRST, LEVEL, LEVELS, NODE};
class Settings { public int $mine = 1; }
class Level {}
"#;

fn backend() -> Backend {
    let backend = create_test_backend_with_stubs();
    backend.update_ast("file:///classes.php", CLASSES);
    backend.update_ast("file:///constants.php", CONSTANTS);
    {
        let mut config = backend.config();
        config.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(config);
    }
    backend
}

fn member_diagnostics(statements: &str) -> Vec<String> {
    let backend = backend();
    let uri = "file:///reader.php";
    let text = format!("{READER}function f(): void {{\n{statements}\n}}\n");
    backend.update_ast(uri, &text);
    let mut out = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, &text, &mut out);
    out.iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

#[test]
fn members_of_an_object_held_by_a_constant_resolve() {
    let diagnostics = member_diagnostics(
        r#"
    DEFAULTS->timeout;
    Defs\DEFAULTS->timeout;
    \Acme\Defs\DEFAULTS->timeout;
    DEFAULTS->value()->depth;
    LEVEL->name;
    LEVEL->label();
    FIRST->label();
    ALIAS->timeout;
    LEVELS[0]->label();
    DEFINED->timeout;
    CYCLE_B->timeout;
    $settings = DEFAULTS;
    $settings->timeout;
    $level = LEVEL;
    $level->label();
"#,
    );
    assert_eq!(diagnostics, Vec::<String>::new());
}

#[test]
fn an_unknown_member_of_a_constant_is_reported_on_the_class_it_holds() {
    let diagnostics = member_diagnostics(
        r#"
    DEFAULTS->nope;
    LEVEL->nope();
    $settings = DEFAULTS;
    $settings->mine;
"#,
    );
    assert_eq!(
        diagnostics,
        vec![
            "Property Acme\\Conf\\Settings::$nope not found",
            "Method Acme\\Conf\\Level::nope() not found",
            "Property Acme\\Conf\\Settings::$mine not found",
        ]
    );
}

/// `new Settings` and the constant `Settings` are spelled alike, and only
/// the `new` tells them apart.
#[test]
fn a_constant_named_like_a_class_is_not_the_class() {
    let diagnostics = member_diagnostics(
        r#"
    Settings->label();
    Settings->mine;
    (new Settings())->mine;
    (new Settings)->mine;
    (new Settings())->label();
"#,
    );
    assert_eq!(
        diagnostics,
        vec![
            "Property Acme\\Conf\\Level::$mine not found",
            "Method Acme\\App\\Settings::label() not found",
        ]
    );
}

#[test]
fn constants_that_name_each_other_end() {
    let diagnostics = member_diagnostics("    CYCLE_A[0]->value()[0]->value();");
    assert!(diagnostics.len() <= 1, "{diagnostics:?}");
}

/// A check on a property read through a constant holds for the next read,
/// until a call may have changed the property.
#[test]
fn a_check_on_a_constants_property_narrows_it() {
    let backend = backend();
    let uri = "file:///reader.php";
    let text = format!(
        "{READER}function want(array $a): void {{}}\nfunction f(): void {{
    if (NODE->next !== null) {{ want(NODE->next); NODE->advance(); want(NODE->next); }}
}}
"
    );
    backend.update_ast(uri, &text);
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri, &text, &mut out);
    let messages: Vec<&str> = out
        .iter()
        .map(|d| message_text(&d.message))
        .filter(|message| message.contains("expects array"))
        .collect();
    assert_eq!(
        messages,
        vec![
            "Argument 1 ($a) expects array, got Acme\\Conf\\Node",
            "Argument 1 ($a) expects array, got ?Acme\\Conf\\Node",
        ]
    );
}

#[tokio::test]
async fn members_complete_after_a_constant() {
    let backend = backend();
    let uri: Uri = "file:///reader.php".parse().unwrap();
    for (subject, expected) in [("DEFAULTS", "timeout"), ("LEVEL", "label()")] {
        let text = format!("{READER}{subject}->\n");
        let line = READER.lines().count() as u32;
        let character = subject.len() as u32 + 2;
        let labels = complete_labels_at(&backend, &uri, &text, line, character).await;
        assert!(
            labels.iter().any(|label| label.starts_with(expected)),
            "{subject}: {labels:?}"
        );
    }
}
