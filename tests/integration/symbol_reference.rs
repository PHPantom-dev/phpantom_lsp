use crate::common::{
    create_psr4_workspace, create_test_backend, create_test_backend_with_function_stubs,
    workspace_uri,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const SOURCE: &str = r#"<?php
namespace App;

use App\Models\Post;

const VERSION = '1.0';

function helper(): void {}

enum Status {
    case Active;
}

class User {
    public const MAX = 10;
    public string $name = '';
    public static int $count = 0;

    public function __construct(private int $id) {}

    public function save(): void {
        $this->save();
        self::create();
        helper();
        echo VERSION;
        echo self::MAX;
        echo $this->name;
        $post = new Post();
    }

    public static function create(): static {
        return new static(1);
    }
}

/**
 * @property string $title
 * @method void archive()
 */
class Admin extends User {
    public function promote(Admin $admin): void {
        $admin->save();
        parent::create();
        $comment = new \App\Models\Comment();
        undefined_function();
    }
}
"#;

/// The reference at the first occurrence of `needle` in [`SOURCE`], with
/// the cursor `offset` bytes into it.
fn reference_at(needle: &str, offset: usize) -> Option<String> {
    reference_in(&create_test_backend(), SOURCE, needle, offset)
}

/// The reference at the first occurrence of `needle` in `source`, opened in
/// `backend`, with the cursor `offset` bytes into it.
fn reference_in(backend: &Backend, source: &str, needle: &str, offset: usize) -> Option<String> {
    let uri = "file:///app.php";
    crate::common::block_on(crate::common::open_php(
        backend,
        &uri.parse().unwrap(),
        source,
    ));
    let byte = source
        .find(needle)
        .unwrap_or_else(|| panic!("needle not found: {needle}"))
        + offset;
    let line = source[..byte].matches('\n').count() as u32;
    let character = (byte - source[..byte].rfind('\n').map_or(0, |n| n + 1)) as u32;
    backend.symbol_reference(uri, source, Position { line, character })
}

fn assert_reference(needle: &str, offset: usize, expected: &str) {
    assert_eq!(
        reference_at(needle, offset).as_deref(),
        Some(expected),
        "cursor in {needle:?}"
    );
}

// ─── Declarations ───────────────────────────────────────────────────────────

#[test]
fn namespace_declaration() {
    assert_reference("namespace App;", 11, "\\App");
}

#[test]
fn class_declaration() {
    assert_reference("class User", 7, "\\App\\User");
}

#[test]
fn enum_declaration_and_case() {
    assert_reference("enum Status", 6, "\\App\\Status");
    assert_reference("case Active", 6, "\\App\\Status::Active");
}

#[test]
fn method_declaration() {
    assert_reference("function save", 10, "\\App\\User::save()");
}

#[test]
fn property_declaration() {
    assert_reference("$name = ''", 2, "\\App\\User::$name");
}

#[test]
fn static_property_declaration() {
    assert_reference("$count", 2, "\\App\\User::$count");
}

#[test]
fn promoted_property_declaration() {
    assert_reference("$id)", 1, "\\App\\User::$id");
}

#[test]
fn class_constant_declaration() {
    assert_reference("MAX = 10", 1, "\\App\\User::MAX");
}

#[test]
fn function_declaration() {
    assert_reference("function helper", 10, "\\App\\helper()");
}

#[test]
fn docblock_property_declaration() {
    assert_reference("$title", 2, "\\App\\Admin::$title");
}

#[test]
fn docblock_method_declaration() {
    assert_reference("archive()", 1, "\\App\\Admin::archive()");
}

#[test]
fn constant_declaration() {
    assert_reference("VERSION = ", 1, "\\App\\VERSION");
}

// ─── Usages ─────────────────────────────────────────────────────────────────

#[test]
fn imported_class_reference() {
    assert_reference("new Post", 5, "\\App\\Models\\Post");
}

#[test]
fn fully_qualified_class_reference() {
    assert_reference("\\App\\Models\\Comment", 5, "\\App\\Models\\Comment");
}

#[test]
fn class_reference_in_type_hint() {
    assert_reference("Admin $admin", 1, "\\App\\Admin");
}

#[test]
fn method_call_on_this() {
    assert_reference("$this->save()", 8, "\\App\\User::save()");
}

#[test]
fn inherited_method_names_declaring_class() {
    assert_reference("$admin->save()", 9, "\\App\\User::save()");
}

#[test]
fn static_method_call() {
    assert_reference("self::create()", 7, "\\App\\User::create()");
}

#[test]
fn self_and_parent_keywords() {
    assert_reference("self::create()", 1, "\\App\\User");
    assert_reference("parent::create()", 1, "\\App\\User");
}

#[test]
fn property_access() {
    assert_reference("$this->name", 8, "\\App\\User::$name");
}

#[test]
fn class_constant_access() {
    assert_reference("self::MAX", 7, "\\App\\User::MAX");
}

#[test]
fn function_call() {
    assert_reference("helper();", 1, "\\App\\helper()");
}

#[test]
fn constant_usage() {
    assert_reference("echo VERSION", 6, "\\App\\VERSION");
}

// ─── Nothing to reference ───────────────────────────────────────────────────

#[test]
fn local_variable_has_no_reference() {
    assert_eq!(reference_at("$post =", 2), None);
}

#[test]
fn undefined_function_has_no_reference() {
    assert_eq!(reference_at("undefined_function()", 1), None);
}

#[test]
fn whitespace_has_no_reference() {
    assert_eq!(reference_at("\n\nclass User", 0), None);
}

#[test]
fn template_parameter_and_type_alias_have_no_reference() {
    let source = "<?php\nnamespace App;\n\n/**\n * @template T\n * @phpstan-type Row array{id: int}\n */\nclass Box {\n    /** @param T $item */\n    public function put($item): void {}\n\n    /** @return Row */\n    public function row(): array { return []; }\n}\n";
    let backend = create_test_backend();
    assert_eq!(reference_in(&backend, source, "T $item", 0), None);
    assert_eq!(reference_in(&backend, source, "Row */", 0), None);
}

#[test]
fn anonymous_class_members_have_no_reference() {
    let source = "<?php\nnamespace App;\n\nclass Base {}\n\n$handler = new class extends Base {\n    public int $count = 0;\n    public function handle(): void {\n        self::handle();\n    }\n};\n$handler->handle();\n";
    let backend = create_test_backend();
    assert_eq!(reference_in(&backend, source, "$count", 1), None);
    assert_eq!(reference_in(&backend, source, "handle(): void", 1), None);
    assert_eq!(reference_in(&backend, source, "self::", 1), None);
    assert_eq!(reference_in(&backend, source, "$handler->handle", 11), None);
    assert_eq!(
        reference_in(&backend, source, "extends Base", 9).as_deref(),
        Some("\\App\\Base")
    );
}

// ─── Across files and through the command ───────────────────────────────────

#[tokio::test]
async fn command_resolves_member_declared_in_another_file() {
    let model = "<?php\nnamespace App\\Models;\n\nclass Post {\n    public function publish(): void {}\n}\n";
    let caller = "<?php\nnamespace App;\n\nuse App\\Models\\Post;\n\nfunction run(Post $post): void {\n    $post->publish();\n}\n";
    let (backend, _dir) = create_psr4_workspace(
        r#"{"autoload":{"psr-4":{"App\\":"src/"}}}"#,
        &[("src/Models/Post.php", model), ("src/run.php", caller)],
    );
    let uri = workspace_uri(&backend, "src/run.php");
    backend.update_ast(uri.as_str(), caller);

    let response = backend
        .execute_command(ExecuteCommandParams {
            command: "phpantom.symbolReference".to_string(),
            arguments: Some(vec![
                serde_json::to_value(&uri).unwrap(),
                serde_json::to_value(Position {
                    line: 6,
                    character: 13,
                })
                .unwrap(),
            ]),
            work_done_progress_params: WorkDoneProgressParams::default(),
        })
        .await
        .unwrap();

    assert_eq!(
        response,
        Some(serde_json::Value::String(
            "\\App\\Models\\Post::publish()".to_string()
        ))
    );
}

#[tokio::test]
async fn command_without_arguments_returns_nothing() {
    let backend = create_test_backend();
    let response = backend
        .execute_command(ExecuteCommandParams {
            command: "phpantom.symbolReference".to_string(),
            arguments: None,
            work_done_progress_params: WorkDoneProgressParams::default(),
        })
        .await
        .unwrap();
    assert_eq!(response, None);
}

#[test]
fn members_declared_in_an_unopened_file() {
    let model = "<?php\nnamespace App\\Models;\n\nclass Post {\n    public const LIMIT = 5;\n    public string $title = '';\n}\n";
    let caller = "<?php\nnamespace App;\n\nuse App\\Models\\Post;\n\nfunction run(Post $post): void {\n    echo $post->title;\n    echo Post::LIMIT;\n}\n";
    let (backend, _dir) = create_psr4_workspace(
        r#"{"autoload":{"psr-4":{"App\\":"src/"}}}"#,
        &[("src/Models/Post.php", model), ("src/run.php", caller)],
    );
    let uri = workspace_uri(&backend, "src/run.php");
    backend.update_ast(uri.as_str(), caller);

    for (position, expected) in [
        (
            Position {
                line: 6,
                character: 17,
            },
            "\\App\\Models\\Post::$title",
        ),
        (
            Position {
                line: 7,
                character: 16,
            },
            "\\App\\Models\\Post::LIMIT",
        ),
    ] {
        assert_eq!(
            backend
                .symbol_reference(uri.as_str(), caller, position)
                .as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn builtin_function_called_in_a_namespace_is_global() {
    let backend = crate::common::create_test_backend_with_function_stubs();
    let uri = "file:///app.php";
    let source = "<?php\nnamespace App;\n\necho str_contains('abc', 'a');\n";
    crate::common::block_on(crate::common::open_php(
        &backend,
        &uri.parse().unwrap(),
        source,
    ));
    assert_eq!(
        backend
            .symbol_reference(
                uri,
                source,
                Position {
                    line: 3,
                    character: 7,
                },
            )
            .as_deref(),
        Some("\\str_contains()")
    );
}

#[test]
fn builtin_members_and_constants_name_their_declarations() {
    let backend = create_test_backend_with_function_stubs();
    let source = "<?php\nnamespace App;\n\n$date = new \\DateTime();\necho $date->format('Y');\necho PHP_EOL;\n";
    assert_eq!(
        reference_in(&backend, source, "format(", 1).as_deref(),
        Some("\\DateTime::format()")
    );
    assert_eq!(
        reference_in(&backend, source, "PHP_EOL", 1).as_deref(),
        Some("\\PHP_EOL")
    );
}

#[test]
fn constant_of_the_namespace_comes_before_the_global_one() {
    let backend = create_test_backend_with_function_stubs();
    let source = "<?php\nnamespace App;\n\nconst PHP_EOL = '';\n\necho PHP_EOL;\necho \\PHP_EOL;\n";
    assert_eq!(
        reference_in(&backend, source, "echo PHP_EOL", 6).as_deref(),
        Some("\\App\\PHP_EOL")
    );
    assert_eq!(
        reference_in(&backend, source, "echo \\PHP_EOL", 7).as_deref(),
        Some("\\PHP_EOL")
    );
}

/// A bare `name()` in `@see` is the documented class's own member before it
/// is a function, as go-to-definition reads it.
#[test]
fn unqualified_see_names_the_documented_class_member_first() {
    let source = "<?php\nnamespace App;\n\nfunction save(): void {}\nfunction helper(): void {}\n\nclass Repo {\n    public function save(): void {}\n}\n\nclass Users extends Repo {\n    /**\n     * @see save()\n     * @see helper()\n     */\n    public function store(): void {}\n}\n";
    let backend = create_test_backend();
    assert_eq!(
        reference_in(&backend, source, "save()\n", 1).as_deref(),
        Some("\\App\\Repo::save()")
    );
    assert_eq!(
        reference_in(&backend, source, "helper()\n", 1).as_deref(),
        Some("\\App\\helper()")
    );
}
