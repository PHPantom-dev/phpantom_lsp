#[cfg(feature = "laravel")]
use crate::common::{LARAVEL_SRC_COMPOSER, create_initialized_psr4_workspace};
use crate::common::{
    create_psr4_workspace, create_test_backend, open_document, open_php, references_response,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// Helper: open a file in the backend and return its code lenses.
fn get_code_lenses(backend: &phpantom_lsp::Backend, uri: &str, content: &str) -> Vec<CodeLens> {
    backend.update_ast(uri, content);
    backend.handle_code_lens(uri, content).unwrap_or_default()
}

/// Helper: extract just the titles from a list of code lenses.
fn lens_titles(lenses: &[CodeLens]) -> Vec<&str> {
    lenses
        .iter()
        .filter_map(|l| l.command.as_ref().map(|c| c.title.as_str()))
        .collect()
}

#[tokio::test]
async fn zero_candidate_reference_lenses_need_no_resolve_requests() {
    let content = r#"<?php
namespace App;

final class LargeTestCase {
    public function case01(): void {}
    public function case02(): void {}
    public function case03(): void {}
    public function case04(): void {}
    public function case05(): void {}
    public function case06(): void {}
    public function case07(): void {}
    public function case08(): void {}
    public function case09(): void {}
    public function case10(): void {}
    public function case11(): void {}
    public function case12(): void {}
    public function case13(): void {}
    public function case14(): void {}
    public function case15(): void {}
    public function case16(): void {}
    public function case17(): void {}
    public function case18(): void {}
    public function case19(): void {}
    public function case20(): void {}
    public function case21(): void {}
    public function case22(): void {}
    public function case23(): void {}
    public function case24(): void {}
    public function case25(): void {}
    public function case26(): void {}
    public function case27(): void {}
    public function case28(): void {}
    public function case29(): void {}
    public function case30(): void {}
    public function case31(): void {}
    public function case32(): void {}
}
"#;
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/LargeTestCase.php", content)],
    );
    let uri = Uri::from_file_path(dir.path().join("src/LargeTestCase.php")).unwrap();
    open_php(&backend, &uri, content).await;

    // Drive workspace indexing through the public LSP path, as a real client
    // would before requesting lenses from an index reported as ready.
    references_response(&backend, &uri, Position::new(3, 12), true).await;

    let lenses = backend
        .code_lens(CodeLensParams {
            text_document: TextDocumentIdentifier { uri },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap()
        .expect("expected declaration reference lenses");
    let reference_lenses: Vec<_> = lenses
        .iter()
        .filter(|lens| {
            lens.command
                .as_ref()
                .is_some_and(|command| command.title.ends_with("references"))
        })
        .collect();

    assert_eq!(reference_lenses.len(), 33);
    assert!(reference_lenses.iter().all(|lens| {
        lens.command
            .as_ref()
            .is_some_and(|command| command.title == "0 references")
            && lens.data.is_none()
    }));
}

#[tokio::test]
async fn member_reference_lens_resolves_only_the_declaring_hierarchy() {
    let order = r#"<?php
namespace App;
final class Order {
    public function save(): void {}
}
function persist(Order $order): void {
    $order->save();
    $order->save();
}
"#;
    let unrelated = r#"<?php
namespace App;
final class Unrelated {
    public function save(): void {}
}
function persistUnrelated(Unrelated $value): void {
    $value->save();
    $value->save();
    $value->save();
}
"#;
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/Order.php", order), ("src/Unrelated.php", unrelated)],
    );
    let uri = Uri::from_file_path(dir.path().join("src/Order.php")).unwrap();
    open_php(&backend, &uri, order).await;

    references_response(&backend, &uri, Position::new(3, 20), false).await;

    let lenses = backend
        .code_lens(CodeLensParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap()
        .expect("expected declaration reference lenses");
    let lens = lenses
        .into_iter()
        .find(|lens| lens.range.start.line == 3 && lens.command.is_none())
        .expect("expected an unresolved reference lens above Order::save");

    let resolved = backend
        .code_lens_resolve(lens)
        .await
        .expect("reference lens should resolve");
    assert_eq!(
        resolved
            .command
            .as_ref()
            .map(|command| command.title.as_str()),
        Some("2 references")
    );
    let locations: Vec<Location> = serde_json::from_value(
        resolved
            .command
            .as_ref()
            .and_then(|command| command.arguments.as_ref())
            .and_then(|arguments| arguments.get(2))
            .cloned()
            .expect("expected reference locations"),
    )
    .expect("reference targets should be locations");
    assert_eq!(locations.len(), 2);
    assert!(locations.iter().all(|location| location.uri == uri));
}

#[tokio::test]
async fn refresh_capable_clients_receive_only_warm_member_reference_lenses() {
    let content = r#"<?php
namespace App;
final class Order {
    public function save(): void {}
}
function persist(Order $order): void {
    $order->save();
}
"#;
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/Order.php", content)],
    );
    let initialize = backend
        .initialize(
            serde_json::from_value(serde_json::json!({
                "capabilities": {
                    "workspace": {
                        "codeLens": { "refreshSupport": true }
                    }
                }
            }))
            .unwrap(),
        )
        .await
        .unwrap();
    assert!(matches!(
        initialize.capabilities.code_lens_provider,
        Some(CodeLensOptions {
            resolve_provider: Some(true),
            ..
        })
    ));

    let uri = Uri::from_file_path(dir.path().join("src/Order.php")).unwrap();
    open_php(&backend, &uri, content).await;
    references_response(&backend, &uri, Position::new(3, 20), false).await;

    let params = CodeLensParams {
        text_document: TextDocumentIdentifier { uri },
        work_done_progress_params: WorkDoneProgressParams::default(),
        partial_result_params: PartialResultParams::default(),
    };
    let cold = backend
        .code_lens(params.clone())
        .await
        .unwrap()
        .unwrap_or_default();
    let cold_lens = cold
        .iter()
        .find(|lens| lens.range.start.line == 3)
        .unwrap_or_else(|| panic!("the member lens should hold its line while cold: {cold:?}"));
    assert_eq!(
        cold_lens
            .command
            .as_ref()
            .map(|command| command.title.as_str()),
        Some("- references"),
        "a cold lens carries a placeholder, not a count it cannot back up"
    );
    assert!(
        cold_lens.data.is_none(),
        "and no resolve payload, which would make the client resolve it eagerly"
    );

    let warm = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let lenses = backend
                .code_lens(params.clone())
                .await
                .unwrap()
                .unwrap_or_default();
            if let Some(lens) = lenses.into_iter().find(|lens| {
                lens.range.start.line == 3
                    && lens
                        .command
                        .as_ref()
                        .is_some_and(|command| command.title == "1 reference")
            }) {
                break lens;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("background member-reference cache did not warm");
    assert!(warm.data.is_none());
}

#[tokio::test]
async fn class_and_function_reference_lenses_resolve_exact_locations() {
    let content = r#"<?php
namespace App;
final class Widget {}
function makeWidget(): Widget { return new Widget(); }
makeWidget();
makeWidget();
"#;
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/functions.php", content)],
    );
    let uri = Uri::from_file_path(dir.path().join("src/functions.php")).unwrap();
    open_php(&backend, &uri, content).await;
    references_response(&backend, &uri, Position::new(2, 12), false).await;

    let lenses = backend
        .code_lens(CodeLensParams {
            text_document: TextDocumentIdentifier { uri },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap()
        .expect("expected class and function reference lenses");

    for (line, expected_title) in [(2, "2 references"), (3, "2 references")] {
        let lens = lenses
            .iter()
            .find(|lens| lens.range.start.line == line && lens.command.is_none())
            .unwrap_or_else(|| panic!("expected an unresolved lens on line {line}: {lenses:?}"));
        let resolved = backend
            .code_lens_resolve(lens.clone())
            .await
            .expect("reference lens should resolve");
        assert_eq!(
            resolved
                .command
                .as_ref()
                .map(|command| command.title.as_str()),
            Some(expected_title)
        );
    }
}

/// The title of the reference lens on `line`, resolved the way a client
/// that displays it does.
async fn resolved_reference_title(
    backend: &phpantom_lsp::Backend,
    uri: &Uri,
    line: u32,
) -> Option<String> {
    let lenses = backend
        .code_lens(CodeLensParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap()
        .unwrap_or_default();
    let lens = lenses
        .into_iter()
        .find(|lens| lens.range.start.line == line)?;
    backend
        .code_lens_resolve(lens)
        .await
        .unwrap()
        .command
        .map(|command| command.title)
}

/// Drive workspace indexing the way a client does before asking for lenses.
async fn warm_workspace_index(backend: &phpantom_lsp::Backend, uri: &Uri, position: Position) {
    references_response(backend, uri, position, false).await;
}

/// The implementation lens on `line`, resolved the way a client that
/// displays it does, as its title and the lines of the locations it lists.
async fn resolved_implementation_lens(
    backend: &phpantom_lsp::Backend,
    lenses: &[CodeLens],
    line: u32,
) -> Option<(String, Vec<u32>)> {
    let lens = lenses.iter().find(|lens| {
        lens.range.start.line == line
            && match &lens.command {
                Some(command) => command.title.contains("implementation"),
                None => {
                    lens.data.as_ref().and_then(|data| data.get("kind"))
                        == Some(&serde_json::json!("phpImplementations"))
                }
            }
    })?;
    let command = backend
        .code_lens_resolve(lens.clone())
        .await
        .unwrap()
        .command?;
    assert_eq!(command.command, "editor.action.showReferences");
    let locations: Vec<Location> =
        serde_json::from_value(command.arguments?.get(2)?.clone()).ok()?;
    Some((
        command.title,
        locations
            .iter()
            .map(|location| location.range.start.line)
            .collect(),
    ))
}

async fn indexed_lenses(content: &str) -> (phpantom_lsp::Backend, Vec<CodeLens>) {
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/Shapes.php", content)],
    );
    let uri = Uri::from_file_path(dir.path().join("src/Shapes.php")).unwrap();
    open_php(&backend, &uri, content).await;
    warm_workspace_index(&backend, &uri, Position::new(2, 12)).await;
    let lenses = backend
        .code_lens(CodeLensParams {
            text_document: TextDocumentIdentifier { uri },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap()
        .unwrap_or_default();
    (backend, lenses)
}

#[tokio::test]
async fn implementation_lenses_list_every_implementation_of_an_interface() {
    let content = r#"<?php
namespace App;
interface Renderable {
    public function render(): string;
}
trait Renders {
    public function render(): string { return ''; }
}
class TraitView implements Renderable {
    use Renders;
}
class ParentView {
    public function render(): string { return ''; }
}
class InheritedView extends ParentView implements Renderable {}
class OwnView implements Renderable {
    public function render(): string { return ''; }
}
abstract class PendingView implements Renderable {}
"#;
    let (backend, lenses) = indexed_lenses(content).await;

    assert_eq!(
        resolved_implementation_lens(&backend, &lenses, 2).await,
        Some(("3 implementations".to_string(), vec![8, 14, 15])),
        "the abstract class is not an implementation: {lenses:?}"
    );
    assert_eq!(
        resolved_implementation_lens(&backend, &lenses, 3).await,
        Some(("3 implementations".to_string(), vec![6, 12, 16])),
        "each implementation is the declaration that supplies the body: {lenses:?}"
    );
}

#[tokio::test]
async fn implementation_lenses_on_an_abstract_class_skip_what_is_not_overridden() {
    let content = r#"<?php
namespace App;
abstract class Shape {
    abstract public function area(): float;
    public function describe(): string { return ''; }
}
final class Circle extends Shape {
    public function area(): float { return 3.14; }
}
abstract class Polygon extends Shape {
    abstract public function area(): float;
}
final class Square extends Polygon {
    public function area(): float { return 1.0; }
}
interface Unused {}
class Concrete {}
final class Sub extends Concrete {}
"#;
    let (backend, lenses) = indexed_lenses(content).await;

    assert_eq!(
        resolved_implementation_lens(&backend, &lenses, 2).await,
        Some(("2 implementations".to_string(), vec![6, 12])),
    );
    assert_eq!(
        resolved_implementation_lens(&backend, &lenses, 3).await,
        Some(("2 implementations".to_string(), vec![7, 13])),
        "an abstract re-declaration is not an implementation: {lenses:?}"
    );
    assert_eq!(
        resolved_implementation_lens(&backend, &lenses, 4).await,
        None,
        "a method nothing overrides has no implementation lens: {lenses:?}"
    );
    assert_eq!(
        resolved_implementation_lens(&backend, &lenses, 15).await,
        Some(("0 implementations".to_string(), vec![])),
    );
    assert_eq!(
        resolved_implementation_lens(&backend, &lenses, 16).await,
        None,
        "a concrete class has no implementation lens: {lenses:?}"
    );
}

#[tokio::test]
async fn a_function_lens_counts_unqualified_calls_from_a_namespaced_file() {
    let helpers = "<?php\nfunction helper(): void {}\n";
    let service =
        "<?php\nnamespace App;\nfunction run(): void {\n    helper();\n    helper();\n}\n";
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/helpers.php", helpers), ("src/Service.php", service)],
    );
    let uri = Uri::from_file_path(dir.path().join("src/helpers.php")).unwrap();
    open_php(&backend, &uri, helpers).await;
    warm_workspace_index(&backend, &uri, Position::new(1, 9)).await;

    assert_eq!(
        resolved_reference_title(&backend, &uri, 1).await.as_deref(),
        Some("2 references"),
        "an unqualified call in a namespaced file falls back to the global function"
    );
}

async fn close_document(backend: &phpantom_lsp::Backend, uri: &Uri) {
    backend
        .did_close(DidCloseTextDocumentParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
        })
        .await;
}

/// The workspace index is walked once, so a file the editor closes has to
/// stay in it: dropping it on close took its references out of every
/// lens until an explicit Find References refreshed the index.
#[tokio::test]
async fn closing_a_workspace_file_keeps_its_references_in_the_lens() {
    let helpers = "<?php\nfunction helper(): void {}\n";
    let service =
        "<?php\nnamespace App;\nfunction run(): void {\n    helper();\n    helper();\n}\n";
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/helpers.php", helpers), ("src/Service.php", service)],
    );
    let helpers_uri = Uri::from_file_path(dir.path().join("src/helpers.php")).unwrap();
    open_php(&backend, &helpers_uri, helpers).await;
    warm_workspace_index(&backend, &helpers_uri, Position::new(1, 9)).await;

    let service_uri = Uri::from_file_path(dir.path().join("src/Service.php")).unwrap();
    open_php(&backend, &service_uri, service).await;
    close_document(&backend, &service_uri).await;

    assert_eq!(
        resolved_reference_title(&backend, &helpers_uri, 1)
            .await
            .as_deref(),
        Some("2 references"),
        "the closed file's calls must still be counted"
    );
}

/// Closing a buffer discards its unsaved edits, so what the index keeps is
/// the file on disk, not the buffer the editor last sent.
#[tokio::test]
async fn closing_a_workspace_file_reindexes_it_from_disk() {
    let helpers = "<?php\nfunction helper(): void {}\n";
    let service =
        "<?php\nnamespace App;\nfunction run(): void {\n    helper();\n    helper();\n}\n";
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/helpers.php", helpers), ("src/Service.php", service)],
    );
    let helpers_uri = Uri::from_file_path(dir.path().join("src/helpers.php")).unwrap();
    open_php(&backend, &helpers_uri, helpers).await;
    warm_workspace_index(&backend, &helpers_uri, Position::new(1, 9)).await;

    let service_uri = Uri::from_file_path(dir.path().join("src/Service.php")).unwrap();
    let unsaved = "<?php\nnamespace App;\nfunction run(): void {\n    helper();\n    helper();\n    helper();\n}\n";
    open_php(&backend, &service_uri, unsaved).await;
    assert_eq!(
        resolved_reference_title(&backend, &helpers_uri, 1)
            .await
            .as_deref(),
        Some("3 references"),
        "the open buffer's calls are counted while it is open"
    );

    close_document(&backend, &service_uri).await;
    assert_eq!(
        resolved_reference_title(&backend, &helpers_uri, 1)
            .await
            .as_deref(),
        Some("2 references"),
        "the unsaved call must go away with the buffer"
    );
}

async fn notify_watched_file(backend: &phpantom_lsp::Backend, uri: &Uri, typ: FileChangeType) {
    backend
        .did_change_watched_files(DidChangeWatchedFilesParams {
            changes: vec![FileEvent {
                uri: uri.clone(),
                kind: typ,
            }],
        })
        .await;
}

/// A `git pull` rewrites files the editor does not have open.  The
/// completed workspace index is not walked again, so the watcher has to
/// re-parse the file or its references drop out of the lens.
#[tokio::test]
async fn a_file_changed_on_disk_keeps_counting_in_the_lens() {
    let helpers = "<?php\nfunction helper(): void {}\n";
    let service =
        "<?php\nnamespace App;\nfunction run(): void {\n    helper();\n    helper();\n}\n";
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/helpers.php", helpers), ("src/Service.php", service)],
    );
    let helpers_uri = Uri::from_file_path(dir.path().join("src/helpers.php")).unwrap();
    open_php(&backend, &helpers_uri, helpers).await;
    warm_workspace_index(&backend, &helpers_uri, Position::new(1, 9)).await;

    let service_path = dir.path().join("src/Service.php");
    std::fs::write(
        &service_path,
        "<?php\nnamespace App;\nfunction run(): void {\n    helper();\n    helper();\n    helper();\n}\n",
    )
    .unwrap();
    let service_uri = Uri::from_file_path(&service_path).unwrap();
    notify_watched_file(&backend, &service_uri, FileChangeType::Changed).await;

    assert_eq!(
        resolved_reference_title(&backend, &helpers_uri, 1)
            .await
            .as_deref(),
        Some("3 references"),
        "the changed file's calls must be counted as they now are on disk"
    );
}

#[tokio::test]
async fn a_file_created_on_disk_counts_in_the_lens() {
    let helpers = "<?php\nfunction helper(): void {}\n";
    let service =
        "<?php\nnamespace App;\nfunction run(): void {\n    helper();\n    helper();\n}\n";
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/helpers.php", helpers), ("src/Service.php", service)],
    );
    let helpers_uri = Uri::from_file_path(dir.path().join("src/helpers.php")).unwrap();
    open_php(&backend, &helpers_uri, helpers).await;
    warm_workspace_index(&backend, &helpers_uri, Position::new(1, 9)).await;

    let job_path = dir.path().join("src/Job.php");
    std::fs::write(
        &job_path,
        "<?php\nnamespace App;\nfunction job(): void {\n    helper();\n}\n",
    )
    .unwrap();
    let job_uri = Uri::from_file_path(&job_path).unwrap();
    notify_watched_file(&backend, &job_uri, FileChangeType::Created).await;

    assert_eq!(
        resolved_reference_title(&backend, &helpers_uri, 1)
            .await
            .as_deref(),
        Some("3 references"),
        "the created file's call must be counted"
    );
}

#[tokio::test]
async fn a_function_lens_ignores_the_case_a_call_is_spelled_with() {
    let helpers = "<?php\nfunction helper(): void {}\n";
    let service = "<?php\nnamespace App;\nfunction run(): void {\n    HELPER();\n}\n";
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/helpers.php", helpers), ("src/Service.php", service)],
    );
    let uri = Uri::from_file_path(dir.path().join("src/helpers.php")).unwrap();
    open_php(&backend, &uri, helpers).await;
    warm_workspace_index(&backend, &uri, Position::new(1, 9)).await;

    assert_eq!(
        resolved_reference_title(&backend, &uri, 1).await.as_deref(),
        Some("1 reference"),
        "PHP function names are case-insensitive"
    );
}

/// A method PHP or Laravel can reach through a static call is indexed under
/// the static member key, so the lens must not answer a conclusive zero from
/// the instance key alone.
#[cfg(feature = "laravel")]
#[tokio::test]
async fn statically_forwarded_instance_method_is_not_reported_as_zero() {
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "vendor/illuminate/" } } }"#,
        &[
            (
                "vendor/illuminate/Model.php",
                "<?php namespace Illuminate\\Database\\Eloquent; abstract class Model { public static function query() {} }",
            ),
            (
                "vendor/illuminate/Builder.php",
                "<?php namespace Illuminate\\Database\\Eloquent; class Builder { /** @return $this */ public function where($c) { return $this; } }",
            ),
            (
                "src/Models/UserBuilder.php",
                r#"<?php
namespace App\Models;
use Illuminate\Database\Eloquent\Builder;
class UserBuilder extends Builder {
    /** @return $this */
    public function active() { return $this; }
}
"#,
            ),
            (
                "src/Models/User.php",
                r#"<?php
namespace App\Models;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Attributes\UseEloquentBuilder;
#[UseEloquentBuilder(UserBuilder::class)]
class User extends Model {}
"#,
            ),
            (
                "usage.php",
                "<?php\nuse App\\Models\\User;\n\nUser::active();\n",
            ),
        ],
    );
    for path in [
        "vendor/illuminate/Builder.php",
        "vendor/illuminate/Model.php",
        "src/Models/UserBuilder.php",
        "src/Models/User.php",
        "usage.php",
    ] {
        let uri = Uri::from_file_path(dir.path().join(path)).unwrap();
        let text = std::fs::read_to_string(dir.path().join(path)).unwrap();
        open_php(&backend, &uri, &text).await;
    }

    let builder_uri = Uri::from_file_path(dir.path().join("src/Models/UserBuilder.php")).unwrap();
    // Drive the workspace index the way a client would before asking for lenses.
    references_response(&backend, &builder_uri, Position::new(5, 21), false).await;

    let lenses = backend
        .code_lens(CodeLensParams {
            text_document: TextDocumentIdentifier::new(builder_uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await
        .unwrap()
        .expect("expected declaration reference lenses");
    let lens = lenses
        .into_iter()
        .find(|lens| lens.range.start.line == 5)
        .expect("expected a reference lens above UserBuilder::active");
    assert!(
        lens.command.is_none(),
        "`User::active()` is indexed as a static access, so a zero drawn from \
         the instance key alone would contradict Find References: {lens:?}"
    );

    let resolved = backend
        .code_lens_resolve(lens)
        .await
        .expect("reference lens should resolve");
    assert_eq!(
        resolved
            .command
            .as_ref()
            .map(|command| command.title.as_str()),
        Some("1 reference")
    );
}

// ─── Basic Override Detection ───────────────────────────────────────────────

#[test]
fn parent_class_method_override() {
    let backend = create_test_backend();
    let content = r#"<?php
class Animal {
    public function speak(): string { return ''; }
    public function eat(): void {}
}

class Dog extends Animal {
    public function speak(): string { return 'woof'; }
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0], "↑ Animal::speak");
}

#[test]
fn interface_method_implementation() {
    let backend = create_test_backend();
    let content = r#"<?php
interface Greetable {
    public function greet(): string;
}

class Greeter implements Greetable {
    public function greet(): string { return 'hello'; }
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0], "◆ Greetable::greet");
}

#[test]
fn no_lens_for_methods_without_prototype() {
    let backend = create_test_backend();
    let content = r#"<?php
class Standalone {
    public function doSomething(): void {}
    public function doMore(): void {}
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);

    assert!(lenses.is_empty());
}

#[test]
fn multiple_overrides_in_one_class() {
    let backend = create_test_backend();
    let content = r#"<?php
class Base {
    public function foo(): void {}
    public function bar(): void {}
    public function baz(): void {}
}

class Child extends Base {
    public function foo(): void {}
    public function bar(): void {}
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"↑ Base::foo"));
    assert!(titles.contains(&"↑ Base::bar"));
}

// ─── Inheritance Chain ──────────────────────────────────────────────────────

#[test]
fn grandparent_override() {
    let backend = create_test_backend();
    let content = r#"<?php
class GrandParent_ {
    public function legacy(): void {}
}

class Parent_ extends GrandParent_ {
}

class Child extends Parent_ {
    public function legacy(): void {}
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 1);
    // Should point to the grandparent since that's where the method
    // is actually declared.
    assert_eq!(titles[0], "↑ GrandParent_::legacy");
}

#[test]
fn parent_overrides_grandparent_lens_points_to_parent() {
    let backend = create_test_backend();
    let content = r#"<?php
class A {
    public function run(): void {}
}

class B extends A {
    public function run(): void {}
}

class C extends B {
    public function run(): void {}
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);

    // B overrides A::run, C overrides B::run (nearest ancestor wins)
    let b_lens: Vec<_> = lenses
        .iter()
        .filter(|l| {
            let line = l.range.start.line;
            // B::run is around line 7
            line > 5 && line < 9
        })
        .collect();
    let c_lens: Vec<_> = lenses
        .iter()
        .filter(|l| {
            let line = l.range.start.line;
            // C::run is around line 11
            line > 9
        })
        .collect();

    assert_eq!(b_lens.len(), 1);
    assert_eq!(b_lens[0].command.as_ref().unwrap().title, "↑ A::run");

    assert_eq!(c_lens.len(), 1);
    assert_eq!(c_lens[0].command.as_ref().unwrap().title, "↑ B::run");
}

// ─── Trait Methods ──────────────────────────────────────────────────────────

#[test]
fn trait_method_override() {
    let backend = create_test_backend();
    let content = r#"<?php
trait Loggable {
    public function log(string $msg): void {}
}

class Service {
    use Loggable;

    public function log(string $msg): void {
        // custom logging
    }
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0], "↑ Loggable::log");
}

// ─── Interface + Parent Combination ─────────────────────────────────────────

#[test]
fn parent_takes_precedence_over_interface() {
    let backend = create_test_backend();
    let content = r#"<?php
interface Renderable {
    public function render(): string;
}

class BaseView implements Renderable {
    public function render(): string { return ''; }
}

class ChildView extends BaseView {
    public function render(): string { return '<div>child</div>'; }
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);

    // BaseView should get ◆ Renderable::render
    let base_lenses: Vec<_> = lenses.iter().filter(|l| l.range.start.line < 9).collect();
    // ChildView should get ↑ BaseView::render (parent wins over interface)
    let child_lenses: Vec<_> = lenses.iter().filter(|l| l.range.start.line >= 9).collect();

    assert_eq!(base_lenses.len(), 1);
    assert_eq!(
        base_lenses[0].command.as_ref().unwrap().title,
        "◆ Renderable::render"
    );

    assert_eq!(child_lenses.len(), 1);
    assert_eq!(
        child_lenses[0].command.as_ref().unwrap().title,
        "↑ BaseView::render"
    );
}

// ─── Constructor Override ───────────────────────────────────────────────────

#[test]
fn constructor_override() {
    let backend = create_test_backend();
    let content = r#"<?php
class BaseModel {
    public function __construct() {}
}

class User extends BaseModel {
    public function __construct(string $name) {
        parent::__construct();
    }
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0], "↑ BaseModel::__construct");
}

// ─── Interface with no Override ─────────────────────────────────────────────

#[test]
fn interface_itself_has_no_lens() {
    let backend = create_test_backend();
    let content = r#"<?php
interface Cacheable {
    public function getCacheKey(): string;
    public function getCacheTTL(): int;
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);

    assert!(lenses.is_empty());
}

// ─── Code Lens Range ────────────────────────────────────────────────────────

#[test]
fn lens_range_is_on_method_line() {
    let backend = create_test_backend();
    let content = r#"<?php
class Base {
    public function process(): void {}
}

class Handler extends Base {
    public function process(): void {}
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);

    assert_eq!(lenses.len(), 1);
    let lens = &lenses[0];
    // The method `process` in Handler is on line 6 (0-based)
    assert_eq!(lens.range.start.line, 6);
    assert_eq!(lens.range.start.character, 4);
}

// ─── Code Lens Command ─────────────────────────────────────────────────────

const OVERRIDE_SOURCE: &str = r#"<?php
class Parent_ {
    public function action(): void {}
}

class Child extends Parent_ {
    public function action(): void {}
}
"#;

#[test]
fn lens_command_uses_navigate_to_prototype_when_client_shows_documents() {
    let backend = create_test_backend();
    backend.set_supports_show_document(true);
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, OVERRIDE_SOURCE);

    assert_eq!(lenses.len(), 1);
    let cmd = lenses[0].command.as_ref().unwrap();
    assert_eq!(cmd.command, "phpantom.navigateToPrototype");
    let args = cmd.arguments.as_ref().unwrap();
    assert_eq!(args.len(), 2);
}

/// A client that never answers `window/showDocument` (Zed) has to be able
/// to act on the lens by itself, so it gets the `showReferences` triple.
#[test]
fn lens_command_uses_show_references_without_show_document() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, OVERRIDE_SOURCE);

    assert_eq!(lenses.len(), 1);
    let cmd = lenses[0].command.as_ref().unwrap();
    assert_eq!(cmd.command, "editor.action.showReferences");
    let args = cmd.arguments.as_ref().unwrap();
    assert_eq!(args.len(), 3);

    serde_json::from_value::<Uri>(args[0].clone()).expect("first argument is the target uri");
    serde_json::from_value::<Position>(args[1].clone())
        .expect("second argument is the target position");
    let locations: Vec<Location> =
        serde_json::from_value(args[2].clone()).expect("third argument is a location list");
    assert_eq!(locations.len(), 1);
    assert_eq!(locations[0].range.start.line, 2);
}

// ─── Multiple Interfaces ────────────────────────────────────────────────────

#[test]
fn implements_multiple_interfaces() {
    let backend = create_test_backend();
    let content = r#"<?php
interface Countable_ {
    public function count(): int;
}

interface Serializable_ {
    public function serialize(): string;
}

class Collection implements Countable_, Serializable_ {
    public function count(): int { return 0; }
    public function serialize(): string { return ''; }
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"◆ Countable_::count"));
    assert!(titles.contains(&"◆ Serializable_::serialize"));
}

// ─── Interface Extends Interface ────────────────────────────────────────────

#[test]
fn interface_extends_interface() {
    let backend = create_test_backend();
    let content = r#"<?php
interface BaseRepo {
    public function find(int $id): ?object;
}

interface UserRepo extends BaseRepo {
    public function findByEmail(string $email): ?object;
}

class EloquentUserRepo implements UserRepo {
    public function find(int $id): ?object { return null; }
    public function findByEmail(string $email): ?object { return null; }
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 2);
    // find() comes from BaseRepo via the extends chain
    assert!(titles.contains(&"◆ BaseRepo::find"));
    assert!(titles.contains(&"◆ UserRepo::findByEmail"));
}

// ─── Cross-File Override ────────────────────────────────────────────────────

#[test]
fn cross_file_parent_class() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/Base.php",
                r#"<?php
namespace App;

class Base {
    public function handle(): void {}
}
"#,
            ),
            (
                "src/Handler.php",
                r#"<?php
namespace App;

class Handler extends Base {
    public function handle(): void {}
}
"#,
            ),
        ],
    );

    let base_uri = crate::common::file_uri(&_dir.path().join("src/Base.php"));
    let handler_uri = crate::common::file_uri(&_dir.path().join("src/Handler.php"));

    let base_content = std::fs::read_to_string(_dir.path().join("src/Base.php")).unwrap();
    let handler_content = std::fs::read_to_string(_dir.path().join("src/Handler.php")).unwrap();

    backend.update_ast(&base_uri, &base_content);
    backend.update_ast(&handler_uri, &handler_content);

    let lenses = backend
        .handle_code_lens(&handler_uri, &handler_content)
        .unwrap_or_default();
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"↑ Base::handle"));
    assert!(titles.contains(&"0 references"));
}

// ─── Abstract Method Implementation ────────────────────────────────────────

#[test]
fn abstract_method_implementation() {
    let backend = create_test_backend();
    let content = r#"<?php
abstract class Shape {
    abstract public function area(): float;
    abstract public function perimeter(): float;
}

class Circle extends Shape {
    public function area(): float { return 3.14; }
    public function perimeter(): float { return 6.28; }
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"↑ Shape::area"));
    assert!(titles.contains(&"↑ Shape::perimeter"));
}

// ─── Static Method Override ─────────────────────────────────────────────────

#[test]
fn static_method_override() {
    let backend = create_test_backend();
    let content = r#"<?php
class Factory {
    public static function create(): static { return new static(); }
}

class UserFactory extends Factory {
    public static function create(): static { return new static(); }
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0], "↑ Factory::create");
}

// ─── Empty File / No Classes ────────────────────────────────────────────────

#[test]
fn empty_file_returns_none() {
    let backend = create_test_backend();
    let content = "<?php\n// nothing here\n";
    let uri = "file:///test.php";
    backend.update_ast(uri, content);
    let result = backend.handle_code_lens(uri, content);

    assert!(result.is_none());
}

// ─── Mixed: Some Methods Override, Some Don't ───────────────────────────────

#[test]
fn only_overriding_methods_get_lenses() {
    let backend = create_test_backend();
    let content = r#"<?php
class Transport {
    public function send(): void {}
}

class EmailTransport extends Transport {
    public function send(): void {}
    public function formatBody(): string { return ''; }
    public function addAttachment(): void {}
}
"#;
    let uri = "file:///test.php";
    let lenses = get_code_lenses(&backend, uri, content);
    let titles = lens_titles(&lenses);

    // Only send() overrides; formatBody and addAttachment are new.
    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0], "↑ Transport::send");
}

// ─── Cross-File Interface Implementation ────────────────────────────────────

#[test]
fn cross_file_interface_implementation() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/Printable.php",
                r#"<?php
namespace App;

interface Printable {
    public function print(): string;
}
"#,
            ),
            (
                "src/Document.php",
                r#"<?php
namespace App;

class Document implements Printable {
    public function print(): string { return 'doc'; }
}
"#,
            ),
        ],
    );

    let iface_uri = crate::common::file_uri(&_dir.path().join("src/Printable.php"));
    let doc_uri = crate::common::file_uri(&_dir.path().join("src/Document.php"));

    let iface_content = std::fs::read_to_string(_dir.path().join("src/Printable.php")).unwrap();
    let doc_content = std::fs::read_to_string(_dir.path().join("src/Document.php")).unwrap();

    backend.update_ast(&iface_uri, &iface_content);
    backend.update_ast(&doc_uri, &doc_content);

    let lenses = backend
        .handle_code_lens(&doc_uri, &doc_content)
        .unwrap_or_default();
    let titles = lens_titles(&lenses);

    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"◆ Printable::print"));
    assert!(titles.contains(&"0 references"));
}

// ─── PHPUnit Coverage Lens ("which tests cover this class") ────────────────
//
// The coverage search runs through the reference index, which only answers
// once the workspace has been indexed, so these use real files on disk
// rather than a bare `create_test_backend()`.

/// Build a workspace, open every file, and return the lenses for `subject`.
fn covers_lens_titles_for(files: &[(&str, &str)], subject: &str) -> Vec<String> {
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "App\\Tests\\": "tests/" } } }"#,
        files,
    );

    for (rel_path, _) in files {
        let path = dir.path().join(rel_path);
        let uri = crate::common::file_uri(&path);
        let content = std::fs::read_to_string(&path).unwrap();
        backend.update_ast(&uri, &content);
    }

    let subject_path = dir.path().join(subject);
    let subject_uri = crate::common::file_uri(&subject_path);
    let subject_content = std::fs::read_to_string(&subject_path).unwrap();

    backend
        .handle_code_lens(&subject_uri, &subject_content)
        .unwrap_or_default()
        .iter()
        .filter_map(|l| l.command.as_ref().map(|c| c.title.clone()))
        .collect()
}

const CALCULATOR: (&str, &str) = (
    "src/Calculator.php",
    r#"<?php
namespace App;

class Calculator {
    public function add(int $a, int $b): int { return $a + $b; }
}
"#,
);

#[test]
fn covers_lens_from_method_level_docblock_tag() {
    let titles = covers_lens_titles_for(
        &[
            CALCULATOR,
            (
                "tests/CalculatorTest.php",
                r#"<?php
namespace App\Tests;

use App\Calculator;

class CalculatorTest {
    /**
     * @covers Calculator
     */
    public function testAdd(): void {}
}
"#,
            ),
        ],
        "src/Calculator.php",
    );

    assert!(
        titles.iter().any(|t| t == "Tests: CalculatorTest"),
        "titles: {titles:?}"
    );
}

#[test]
fn covers_lens_from_class_level_covers_default_class() {
    let titles = covers_lens_titles_for(
        &[
            CALCULATOR,
            (
                "tests/CalculatorTest.php",
                r#"<?php
namespace App\Tests;

/**
 * @coversDefaultClass \App\Calculator
 */
class CalculatorTest {
    /**
     * @covers ::add
     */
    public function testAdd(): void {}
}
"#,
            ),
        ],
        "src/Calculator.php",
    );

    assert!(
        titles.iter().any(|t| t == "Tests: CalculatorTest"),
        "titles: {titles:?}"
    );
}

#[test]
fn covers_lens_from_covers_class_attribute() {
    let titles = covers_lens_titles_for(
        &[
            CALCULATOR,
            (
                "tests/CalculatorTest.php",
                r#"<?php
namespace App\Tests;

use App\Calculator;
use PHPUnit\Framework\Attributes\CoversClass;

#[CoversClass(Calculator::class)]
class CalculatorTest {
    public function testAdd(): void {}
}
"#,
            ),
        ],
        "src/Calculator.php",
    );

    assert!(
        titles.iter().any(|t| t == "Tests: CalculatorTest"),
        "titles: {titles:?}"
    );
}

#[test]
fn covers_lens_from_covers_class_attribute_written_as_a_string() {
    let titles = covers_lens_titles_for(
        &[
            CALCULATOR,
            (
                "tests/CalculatorTest.php",
                r#"<?php
namespace App\Tests;

use PHPUnit\Framework\Attributes\CoversClass;

#[CoversClass('App\Calculator')]
class CalculatorTest {
    public function testAdd(): void {}
}
"#,
            ),
        ],
        "src/Calculator.php",
    );

    assert!(
        titles.iter().any(|t| t == "Tests: CalculatorTest"),
        "titles: {titles:?}"
    );
}

#[test]
fn covers_lens_counts_multiple_covering_tests() {
    let titles = covers_lens_titles_for(
        &[
            CALCULATOR,
            (
                "tests/CalculatorAddTest.php",
                r#"<?php
namespace App\Tests;

use App\Calculator;

/**
 * @covers Calculator
 */
class CalculatorAddTest {
    public function testAdd(): void {}
}
"#,
            ),
            (
                "tests/CalculatorRegressionTest.php",
                r#"<?php
namespace App\Tests;

use App\Calculator;

/**
 * @covers Calculator
 */
class CalculatorRegressionTest {
    public function testRegression(): void {}
}
"#,
            ),
        ],
        "src/Calculator.php",
    );

    assert!(
        titles.iter().any(|t| t == "Tests: 2 tests"),
        "titles: {titles:?}"
    );
}

#[test]
fn no_covers_lens_for_an_uncovered_class() {
    let titles = covers_lens_titles_for(&[CALCULATOR], "src/Calculator.php");

    assert!(
        !titles.iter().any(|t| t.starts_with("Tests:")),
        "titles: {titles:?}"
    );
}

#[test]
fn an_ordinary_reference_is_not_a_covers_lens() {
    // `new Calculator()` names the class without declaring coverage for it,
    // so it must not be mistaken for a covering test.
    let titles = covers_lens_titles_for(
        &[
            CALCULATOR,
            (
                "src/Consumer.php",
                r#"<?php
namespace App;

class Consumer {
    public function run(): int {
        return (new Calculator())->add(1, 2);
    }
}
"#,
            ),
        ],
        "src/Calculator.php",
    );

    assert!(
        !titles.iter().any(|t| t.starts_with("Tests:")),
        "titles: {titles:?}"
    );
}

// ─── Reference counts on declarations ───────────────────────────────────
//
// These drive `handle_code_lens` / `resolve_code_lens_item` directly so a
// count is asserted the way a client that displays the lens sees it, with
// the background search run to completion first.

/// Seed `uri` as an open file the way `didOpen` would, for a client that
/// supports lens refresh and a workspace that has finished indexing.
fn seed_open_file(backend: &phpantom_lsp::Backend, uri: &str, content: &str) {
    backend
        .open_files()
        .write()
        .insert(uri.to_string(), std::sync::Arc::new(content.to_string()));
    backend.update_ast(uri, content);
    backend.mark_workspace_indexed();
    backend.set_supports_code_lens_refresh(true);
}

/// Open a file and return its lenses once the member references the first
/// request queued have been computed.
fn declaration_lenses(backend: &phpantom_lsp::Backend, uri: &str, content: &str) -> Vec<CodeLens> {
    seed_open_file(backend, uri, content);

    backend.handle_code_lens(uri, content);
    backend.compute_pending_member_ref_counts();
    backend.handle_code_lens(uri, content).unwrap_or_default()
}

/// The title of the lens on `line`, resolved the way a client that
/// displays it would.
fn title_on_line(
    backend: &phpantom_lsp::Backend,
    lenses: &[CodeLens],
    line: u32,
) -> Option<String> {
    let lens = lenses.iter().find(|lens| lens.range.start.line == line)?;
    backend
        .resolve_code_lens_item(lens.clone())
        .command
        .map(|command| command.title)
}

/// The title of the lens on `line` as `handle_code_lens` returns it,
/// without the resolve round-trip.
fn unresolved_title_on_line(lenses: &[CodeLens], line: u32) -> Option<String> {
    lenses
        .iter()
        .find(|lens| lens.range.start.line == line)
        .and_then(|lens| lens.command.as_ref())
        .map(|command| command.title.clone())
}

#[test]
fn a_function_nothing_calls_is_reported_as_zero() {
    let backend = create_test_backend();

    let lenses = declaration_lenses(
        &backend,
        "file:///helpers.php",
        "<?php\nfunction unused(): void {}\n",
    );

    assert_eq!(
        title_on_line(&backend, &lenses, 1).as_deref(),
        Some("0 references"),
        "a file with no classes at all still reports its functions"
    );
}

#[test]
fn a_magic_method_gets_no_reference_lens() {
    let backend = create_test_backend();
    let content = r#"<?php
class User {
    public function __construct() {}
    public function save(): void {}
}
"#;

    let lenses = declaration_lenses(&backend, "file:///test.php", content);

    assert!(lenses.iter().any(|lens| lens.range.start.line == 1));
    assert!(lenses.iter().any(|lens| lens.range.start.line == 3));
    assert!(!lenses.iter().any(|lens| lens.range.start.line == 2));
}

#[test]
fn a_member_lens_ignores_a_member_of_the_same_name_on_another_class() {
    let backend = create_test_backend();
    let content = r#"<?php
class User {
    public int $id = 0;
    public function save(): void {}
}
class Order {
    public int $id = 0;
    public function save(): void {}
}
function persist(Order $order): void {
    echo $order->id;
    $order->save();
}
"#;

    let lenses = declaration_lenses(&backend, "file:///test.php", content);

    assert_eq!(
        title_on_line(&backend, &lenses, 2).as_deref(),
        Some("0 references")
    );
    assert_eq!(
        title_on_line(&backend, &lenses, 3).as_deref(),
        Some("0 references")
    );
    assert_eq!(
        title_on_line(&backend, &lenses, 6).as_deref(),
        Some("1 reference")
    );
    assert_eq!(
        title_on_line(&backend, &lenses, 7).as_deref(),
        Some("1 reference")
    );
}

#[test]
fn a_property_and_a_method_of_the_same_name_are_counted_apart() {
    let backend = create_test_backend();
    let content = r#"<?php
class User {
    public string $email = '';
    public function email(): string { return $this->email; }
}
function show(User $user): string {
    $user->email();
    return $user->email();
}
"#;

    let lenses = declaration_lenses(&backend, "file:///test.php", content);

    assert_eq!(
        title_on_line(&backend, &lenses, 2).as_deref(),
        Some("1 reference")
    );
    assert_eq!(
        title_on_line(&backend, &lenses, 3).as_deref(),
        Some("2 references")
    );
}

#[test]
fn a_member_lens_counts_references_through_a_subclass() {
    let backend = create_test_backend();
    let content = r#"<?php
class Model {
    public function save(): void {}
}
class Order extends Model {
}
function persist(Order $order, Model $model): void {
    $order->save();
    $model->save();
}
"#;

    let lenses = declaration_lenses(&backend, "file:///test.php", content);

    assert_eq!(
        title_on_line(&backend, &lenses, 2).as_deref(),
        Some("2 references")
    );
}

/// A method that overrides a parent still gets its own reference-count
/// lens alongside the `↑ Parent::method` navigation lens (GH #412):
/// implementing a contract should not hide the usage count.
#[test]
fn an_overriding_method_keeps_its_reference_count_lens() {
    let backend = create_test_backend();
    let content = r#"<?php
class Shape {
    public function area(): float { return 0.0; }
}
class Circle extends Shape {
    public function area(): float { return 3.14; }
}
function measure(Circle $circle): void {
    $circle->area();
}
"#;

    let lenses = declaration_lenses(&backend, "file:///test.php", content);
    let titles: Vec<String> = lenses
        .iter()
        .filter(|lens| lens.range.start.line == 5)
        .map(|lens| backend.resolve_code_lens_item(lens.clone()))
        .filter_map(|lens| lens.command.map(|c| c.title))
        .collect();

    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"↑ Shape::area".to_string()));
    assert!(titles.contains(&"1 reference".to_string()));
}

#[test]
fn a_class_lens_ignores_a_class_of_the_same_name_in_another_namespace() {
    let backend = create_test_backend();
    let content = r#"<?php
class Widget {}
namespace App;
class Widget {}
function build(): void {
    $first = new \App\Widget();
    $second = new \App\Widget();
}
"#;

    let lenses = declaration_lenses(&backend, "file:///test.php", content);

    assert_eq!(
        title_on_line(&backend, &lenses, 1).as_deref(),
        Some("0 references")
    );
    assert_eq!(
        title_on_line(&backend, &lenses, 3).as_deref(),
        Some("2 references")
    );
}

#[test]
fn a_new_parent_class_recomputes_the_count() {
    const URI: &str = "file:///test.php";
    let backend = create_test_backend();
    let unrelated = r#"<?php
class Model {
    public function save(): void {}
}
class Order {
    public function save(): void {}
}
function persist(Order $order): void {
    $order->save();
}
"#;
    let lenses = declaration_lenses(&backend, URI, unrelated);
    assert_eq!(
        unresolved_title_on_line(&lenses, 2).as_deref(),
        Some("0 references")
    );

    let inherited = unrelated.replace(
        "class Order {\n    public function save(): void {}",
        "class Order extends Model {",
    );
    seed_open_file(&backend, URI, &inherited);
    backend.handle_code_lens(URI, &inherited);
    assert!(backend.compute_pending_member_ref_counts());
    let lenses = backend
        .handle_code_lens(URI, &inherited)
        .unwrap_or_default();
    assert_eq!(
        unresolved_title_on_line(&lenses, 2).as_deref(),
        Some("1 reference")
    );
}

#[test]
fn chain_cache_does_not_leak_a_resolution_across_files() {
    let backend = create_test_backend();

    const URI_A: &str = "file:///PenA.php";
    const URI_B: &str = "file:///PenB.php";
    const URI_CONSUMER_A: &str = "file:///ConsumerA.php";
    const URI_CONSUMER_B: &str = "file:///ConsumerB.php";

    // Two unrelated classes that happen to share a bare name and an
    // identically-shaped `make()->write()` chain, each imported under
    // that bare name by its own consumer file.
    let pen_a = r#"<?php
namespace App\A;

class Pen {
    public static function make(): self {
        return new self();
    }

    public function write(): void {}
}
"#;
    let pen_b = pen_a.replace("App\\A", "App\\B");

    let consumer_a = r#"<?php
namespace App;

use App\A\Pen;

function useA(): void {
    Pen::make()->write();
}
"#;
    let consumer_b = consumer_a
        .replace("App\\A", "App\\B")
        .replace("useA", "useB");

    seed_open_file(&backend, URI_A, pen_a);
    seed_open_file(&backend, URI_B, &pen_b);
    seed_open_file(&backend, URI_CONSUMER_A, consumer_a);
    seed_open_file(&backend, URI_CONSUMER_B, &consumer_b);

    // Queue both `write()` declarations for a count, then resolve them in
    // the same `compute_pending_member_ref_counts` pass so both consumer
    // files are scanned under one chain-cache activation — the scenario
    // where a text-only cache key leaks a resolution from one file's `use`
    // scope into the other's.
    backend.handle_code_lens(URI_A, pen_a);
    backend.handle_code_lens(URI_B, &pen_b);
    backend.compute_pending_member_ref_counts();

    assert_eq!(
        unresolved_title_on_line(
            &backend.handle_code_lens(URI_A, pen_a).unwrap_or_default(),
            8
        )
        .as_deref(),
        Some("1 reference"),
        "App\\A\\Pen::write must only count ConsumerA's call, not ConsumerB's \
         identically-spelled `Pen::make()->write()` against `App\\B\\Pen`"
    );
    assert_eq!(
        unresolved_title_on_line(
            &backend.handle_code_lens(URI_B, &pen_b).unwrap_or_default(),
            8
        )
        .as_deref(),
        Some("1 reference"),
        "App\\B\\Pen::write must only count ConsumerB's call"
    );
}

/// A receiver walk resolves only the member names the search asked about,
/// and caches the file under those names.  A later search for a different
/// name in an already-walked file has to walk it again rather than read the
/// narrower entry as "this file has no receivers".
#[test]
fn a_second_member_name_is_still_found_in_an_already_walked_file() {
    let backend = create_test_backend();

    const URI_ALPHA: &str = "file:///Alpha.php";
    const URI_BETA: &str = "file:///Beta.php";
    const URI_CONSUMER: &str = "file:///Consumer.php";

    let alpha = r#"<?php
namespace App;

class Alpha {
    public function ring(): void {}
}
"#;
    let beta = r#"<?php
namespace App;

class Beta {
    public function chime(): void {}
}
"#;
    // One file calls both, so the first count walks it for `ring` alone and
    // the second has to come back for `chime`.
    let consumer = r#"<?php
namespace App;

function play(Alpha $alpha, Beta $beta): void {
    $alpha->ring();
    $beta->chime();
}
"#;

    seed_open_file(&backend, URI_ALPHA, alpha);
    seed_open_file(&backend, URI_BETA, beta);
    seed_open_file(&backend, URI_CONSUMER, consumer);

    backend.handle_code_lens(URI_ALPHA, alpha);
    backend.compute_pending_member_ref_counts();
    assert_eq!(
        unresolved_title_on_line(
            &backend
                .handle_code_lens(URI_ALPHA, alpha)
                .unwrap_or_default(),
            4
        )
        .as_deref(),
        Some("1 reference"),
        "Alpha::ring is called once from Consumer.php"
    );

    backend.handle_code_lens(URI_BETA, beta);
    backend.compute_pending_member_ref_counts();
    assert_eq!(
        unresolved_title_on_line(
            &backend.handle_code_lens(URI_BETA, beta).unwrap_or_default(),
            4
        )
        .as_deref(),
        Some("1 reference"),
        "Beta::chime is called once from Consumer.php, which the count for \
         Alpha::ring already walked for `ring` alone"
    );
}

#[tokio::test]
async fn the_request_path_counts_off_the_request() {
    const URI: &str = "file:///test.php";
    const ONE_CALL: &str = r#"<?php
class Order {
    public function save(): void {}
}
function persist(Order $order): void {
    $order->save();
}
"#;
    let backend = create_test_backend();
    seed_open_file(&backend, URI, ONE_CALL);

    let params = CodeLensParams {
        text_document: TextDocumentIdentifier {
            uri: Uri::parse(URI).unwrap(),
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };

    let first = backend
        .code_lens(params.clone())
        .await
        .unwrap()
        .unwrap_or_default();
    assert_eq!(
        unresolved_title_on_line(&first, 2).as_deref(),
        Some("- references"),
        "the first request answers before the count is known"
    );

    let counted = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let lenses = backend
                .code_lens(params.clone())
                .await
                .unwrap()
                .unwrap_or_default();
            if let Some(title) = unresolved_title_on_line(&lenses, 2)
                && title != "- references"
            {
                break title;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the background count did not land");
    assert_eq!(counted, "1 reference");
}

#[cfg(feature = "laravel")]
#[test]
fn a_model_scope_or_accessor_lens_counts_the_name_it_is_used_by() {
    const MODEL_URI: &str = "file:///Author.php";
    const USAGE_URI: &str = "file:///usage.php";
    const LATER_URI: &str = "file:///later.php";
    let backend = create_test_backend();
    let model = r#"<?php
namespace Illuminate\Database\Eloquent {
    abstract class Model {}
}
namespace App {
    use Illuminate\Database\Eloquent\Model;
    class Author extends Model {
        public function scopeActive($query): void {}
        public function getDisplayNameAttribute(): string { return ''; }
    }
}
"#;
    let usage = r#"<?php
function show(\App\Author $author): void {
    \App\Author::active();
    echo $author->display_name;
}
"#;
    seed_open_file(&backend, USAGE_URI, usage);
    let lenses = declaration_lenses(&backend, MODEL_URI, model);
    assert_eq!(
        unresolved_title_on_line(&lenses, 7).as_deref(),
        Some("1 reference")
    );
    assert_eq!(
        unresolved_title_on_line(&lenses, 8).as_deref(),
        Some("1 reference")
    );

    // A file that held no reference before gains one under the magic name,
    // which has to mark the accessor's count stale.
    let later = r#"<?php
function list_author(\App\Author $author): void {
    echo $author->display_name;
}
"#;
    seed_open_file(&backend, LATER_URI, later);
    backend.handle_code_lens(MODEL_URI, model);
    assert!(backend.compute_pending_member_ref_counts());
    let lenses = backend
        .handle_code_lens(MODEL_URI, model)
        .unwrap_or_default();
    assert_eq!(
        unresolved_title_on_line(&lenses, 8).as_deref(),
        Some("2 references")
    );
}

// ─── Doctrine entity and repository lenses ─────────────────────────────────

const DOCTRINE_COMPOSER: &str = r#"{
    "require": { "doctrine/doctrine-bundle": "^2.10" },
    "autoload": { "psr-4": {
        "App\\": "src/",
        "Doctrine\\Bundle\\DoctrineBundle\\Repository\\": "vendor-stubs/"
    } }
}"#;

const SERVICE_ENTITY_REPOSITORY: &str = "<?php\nnamespace Doctrine\\Bundle\\DoctrineBundle\\Repository;\nclass ServiceEntityRepository {}\n";

fn uri_for(dir: &tempfile::TempDir, rel: &str) -> Uri {
    Uri::from_file_path(dir.path().join(rel)).unwrap()
}

/// The lenses of the classes in `rel`, after opening every file in `files`.
async fn doctrine_lens_titles(files: &[(&str, &str)], rel: &str) -> Vec<String> {
    let (backend, dir) = create_psr4_workspace(DOCTRINE_COMPOSER, files);
    for (path, content) in files {
        let language = if path.ends_with(".php") {
            "php"
        } else if path.ends_with(".xml") {
            "xml"
        } else {
            "yaml"
        };
        open_document(&backend, &uri_for(&dir, path), language, content).await;
    }
    let content = files.iter().find(|(path, _)| *path == rel).unwrap().1;
    let lenses = backend
        .handle_code_lens(uri_for(&dir, rel).as_ref(), content)
        .unwrap_or_default();
    lens_titles(&lenses)
        .into_iter()
        .filter(|title| title.starts_with("Doctrine"))
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn doctrine_mapping_lenses_link_entity_and_configured_repository() {
    let entity_php = "<?php\nnamespace App\\Entity;\nclass User {}\n";
    let repo_php = "<?php\nnamespace App\\Storage;\nclass SpecialUserStore {}\n";
    let doctrine_xml = r#"<doctrine-mapping>
  <entity name="App\Entity\User" repository-class="App\Storage\SpecialUserStore" />
</doctrine-mapping>
"#;
    let files = [
        ("src/Entity/User.php", entity_php),
        ("src/Storage/SpecialUserStore.php", repo_php),
        ("config/doctrine/User.orm.xml", doctrine_xml),
    ];

    assert_eq!(
        doctrine_lens_titles(&files, "src/Entity/User.php").await,
        vec!["Doctrine repository: SpecialUserStore"]
    );
    assert_eq!(
        doctrine_lens_titles(&files, "src/Storage/SpecialUserStore.php").await,
        vec!["Doctrine entity: User"]
    );
}

#[tokio::test]
async fn doctrine_yaml_mapping_names_the_repository() {
    let entity_php = "<?php\nnamespace App\\Entity;\nclass User {}\n";
    let repo_php = "<?php\nnamespace App\\Storage;\nclass SpecialUserStore {}\n";
    let doctrine_yaml =
        "App\\Entity\\User:\n  type: entity\n  repositoryClass: App\\Storage\\SpecialUserStore\n";
    let files = [
        ("src/Entity/User.php", entity_php),
        ("src/Storage/SpecialUserStore.php", repo_php),
        ("config/doctrine/User.orm.yaml", doctrine_yaml),
    ];

    assert_eq!(
        doctrine_lens_titles(&files, "src/Entity/User.php").await,
        vec!["Doctrine repository: SpecialUserStore"]
    );
}

#[tokio::test]
async fn doctrine_repository_convention_links_entity_and_repository() {
    let entity_php = "<?php\nnamespace App\\Entity;\nclass User {}\n";
    let repo_php = "<?php\nnamespace App\\Repository;\nuse Doctrine\\Bundle\\DoctrineBundle\\Repository\\ServiceEntityRepository;\nclass UserRepository extends ServiceEntityRepository {}\n";
    let files = [
        ("src/Entity/User.php", entity_php),
        ("src/Repository/UserRepository.php", repo_php),
        (
            "vendor-stubs/ServiceEntityRepository.php",
            SERVICE_ENTITY_REPOSITORY,
        ),
    ];

    assert_eq!(
        doctrine_lens_titles(&files, "src/Repository/UserRepository.php").await,
        vec!["Doctrine entity: User"]
    );
    assert_eq!(
        doctrine_lens_titles(&files, "src/Entity/User.php").await,
        vec!["Doctrine repository: UserRepository"]
    );
}

/// A class that only shares Doctrine's naming convention is not a Doctrine
/// repository, so neither it nor the class it is named after gets a lens.
#[tokio::test]
async fn a_repository_by_name_alone_gets_no_doctrine_lenses() {
    let model_php = "<?php\nnamespace App\\Models;\nclass User {}\n";
    let repo_php = "<?php\nnamespace App\\Repositories;\nclass UserRepository {}\n";
    let files = [
        ("src/Models/User.php", model_php),
        ("src/Repositories/UserRepository.php", repo_php),
    ];

    assert!(
        doctrine_lens_titles(&files, "src/Models/User.php")
            .await
            .is_empty()
    );
    assert!(
        doctrine_lens_titles(&files, "src/Repositories/UserRepository.php")
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn a_constant_lens_does_not_count_a_same_named_method_or_property() {
    let tag = concat!(
        "<?php\n",
        "namespace App;\n",
        "class Tag {\n",
        "    const name = 'tag';\n",
        "    public string $name = 'tag';\n",
        "    public function name(): string {\n",
        "        return self::name . $this->name . $this->name();\n",
        "    }\n",
        "}\n",
        "echo Tag::name;\n",
    );
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/Tag.php", tag)],
    );
    let uri = Uri::from_file_path(dir.path().join("src/Tag.php")).unwrap();
    open_php(&backend, &uri, tag).await;
    warm_workspace_index(&backend, &uri, Position::new(3, 11)).await;

    assert_eq!(
        resolved_reference_title(&backend, &uri, 3).await.as_deref(),
        Some("2 references"),
        "`self::name` and `Tag::name` read the constant; the rest are the method and property"
    );
}

#[tokio::test]
async fn a_constant_and_a_same_named_static_member_keep_their_own_counts() {
    let config = concat!(
        "<?php\n",
        "namespace App;\n",
        "enum Config {\n",
        "    const path = '/etc';\n",
        "    case Hearts;\n",
        "    public static string $path = '/tmp';\n",
        "    public static function Hearts(): self { return self::Hearts; }\n",
        "}\n",
        "echo Config::path;\n",
        "echo Config::$path . Config::$path;\n",
        "Config::Hearts(); Config::Hearts(); Config::Hearts();\n",
    );
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/Config.php", config)],
    );
    let uri = Uri::from_file_path(dir.path().join("src/Config.php")).unwrap();
    open_php(&backend, &uri, config).await;
    warm_workspace_index(&backend, &uri, Position::new(3, 11)).await;

    // Each pair is static, so a count cached for the first must not be
    // served for the second.
    for (line, expected) in [
        (3, "1 reference"),
        (5, "2 references"),
        (4, "1 reference"),
        (6, "3 references"),
    ] {
        assert_eq!(
            resolved_reference_title(&backend, &uri, line)
                .await
                .as_deref(),
            Some(expected),
            "lens on line {line}"
        );
    }
}

// ─── Test pairing by naming convention ─────────────────────────────────────

const LARAVEL_COMPOSER: &str = r#"{ "autoload": { "psr-4": { "App\\": "app/" } }, "autoload-dev": { "psr-4": { "Tests\\": "tests/" } } }"#;

const INVOICE: (&str, &str) = (
    "app/Billing/Invoice.php",
    "<?php\nnamespace App\\Billing;\n\nclass Invoice {}\n",
);

const INVOICE_UNIT_TEST: (&str, &str) = (
    "tests/Unit/Billing/InvoiceTest.php",
    "<?php\nnamespace Tests\\Unit\\Billing;\n\nclass InvoiceTest {}\n",
);

/// A lens as `(title, targets as (file relative to the workspace, line), lens line)`.
type PairingLens = (String, Vec<(String, u32)>, u32);

/// The lenses on `file` whose title starts with `prefix`.
fn pairing_lenses(
    composer: &str,
    files: &[(&str, &str)],
    file: &str,
    prefix: &str,
) -> Vec<PairingLens> {
    let (backend, dir) = create_psr4_workspace(composer, files);
    for (rel_path, content) in files {
        let uri = crate::common::file_uri(&dir.path().join(rel_path));
        backend.update_ast(&uri, content);
    }
    let uri = crate::common::file_uri(&dir.path().join(file));
    let content = std::fs::read_to_string(dir.path().join(file)).unwrap();
    let root = format!("{}/", crate::common::file_uri(dir.path()));

    backend
        .handle_code_lens(&uri, &content)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|lens| {
            let command = lens.command?;
            if !command.title.starts_with(prefix) {
                return None;
            }
            let arguments = command.arguments.unwrap_or_default();
            let locations: Vec<Location> = match command.command.as_str() {
                "editor.action.showReferences" => {
                    serde_json::from_value(arguments[2].clone()).unwrap()
                }
                _ => vec![Location {
                    uri: serde_json::from_value(arguments[0].clone()).unwrap(),
                    range: Range {
                        start: serde_json::from_value(arguments[1].clone()).unwrap(),
                        end: serde_json::from_value(arguments[1].clone()).unwrap(),
                    },
                }],
            };
            let targets = locations
                .into_iter()
                .map(|location| {
                    let target = location.uri.as_str().replace(&root, "");
                    (target, location.range.start.line)
                })
                .collect();
            Some((command.title, targets, lens.range.start.line))
        })
        .collect()
}

#[test]
fn a_class_links_to_the_test_its_path_mirrors() {
    let lenses = pairing_lenses(
        LARAVEL_COMPOSER,
        &[INVOICE, INVOICE_UNIT_TEST],
        INVOICE.0,
        "Tests:",
    );
    assert_eq!(
        lenses,
        vec![(
            "Tests: InvoiceTest".to_string(),
            vec![(INVOICE_UNIT_TEST.0.to_string(), 3)],
            3
        )]
    );
}

#[test]
fn a_test_links_back_to_the_class_its_path_mirrors() {
    let lenses = pairing_lenses(
        LARAVEL_COMPOSER,
        &[INVOICE, INVOICE_UNIT_TEST],
        INVOICE_UNIT_TEST.0,
        "Test subject",
    );
    assert_eq!(
        lenses,
        vec![(
            "Test subject: Invoice".to_string(),
            vec![(INVOICE.0.to_string(), 3)],
            3
        )]
    );
}

#[test]
fn a_test_root_without_a_grouping_directory_pairs_both_ways() {
    let composer = r#"{ "autoload": { "psr-4": { "App\\": "src/" } }, "autoload-dev": { "psr-4": { "App\\Tests\\": "tests/" } } }"#;
    let invoice = (
        "src/Billing/Invoice.php",
        "<?php\nnamespace App\\Billing;\n\nclass Invoice {}\n",
    );
    let test = (
        "tests/Billing/InvoiceTest.php",
        "<?php\nnamespace App\\Tests\\Billing;\n\nclass InvoiceTest {}\n",
    );
    let files = [invoice, test];

    let forward = pairing_lenses(composer, &files, invoice.0, "Tests:");
    assert_eq!(forward[0].0, "Tests: InvoiceTest");
    assert_eq!(forward[0].1, vec![(test.0.to_string(), 3)]);

    let back = pairing_lenses(composer, &files, test.0, "Test subject");
    assert_eq!(back[0].0, "Test subject: Invoice");
    assert_eq!(back[0].1, vec![(invoice.0.to_string(), 3)]);
}

#[test]
fn a_pest_file_pairs_both_ways_at_its_top() {
    let pest = (
        "tests/Feature/Billing/InvoiceTest.php",
        "<?php\n\nit('totals the lines', function () {\n    expect(true)->toBeTrue();\n});\n",
    );
    let files = [INVOICE, pest];

    let forward = pairing_lenses(LARAVEL_COMPOSER, &files, INVOICE.0, "Tests:");
    assert_eq!(
        forward,
        vec![(
            "Tests: InvoiceTest".to_string(),
            vec![(pest.0.to_string(), 0)],
            3
        )]
    );

    let back = pairing_lenses(LARAVEL_COMPOSER, &files, pest.0, "Test subject");
    assert_eq!(
        back,
        vec![(
            "Test subject: Invoice".to_string(),
            vec![(INVOICE.0.to_string(), 3)],
            0
        )]
    );
}

#[test]
fn unit_and_feature_tests_of_one_class_are_listed_together() {
    let feature = (
        "tests/Feature/Billing/InvoiceTest.php",
        "<?php\nnamespace Tests\\Feature\\Billing;\n\nclass InvoiceTest {}\n",
    );
    let lenses = pairing_lenses(
        LARAVEL_COMPOSER,
        &[INVOICE, INVOICE_UNIT_TEST, feature],
        INVOICE.0,
        "Tests:",
    );
    assert_eq!(
        lenses,
        vec![(
            "Tests: 2 tests".to_string(),
            vec![
                (feature.0.to_string(), 3),
                (INVOICE_UNIT_TEST.0.to_string(), 3)
            ],
            3
        )]
    );
}

#[test]
fn a_test_found_by_coverage_and_by_name_is_listed_once() {
    let test = (
        "tests/Unit/Billing/InvoiceTest.php",
        "<?php\nnamespace Tests\\Unit\\Billing;\n\nuse App\\Billing\\Invoice;\nuse PHPUnit\\Framework\\Attributes\\CoversClass;\n\n#[CoversClass(Invoice::class)]\nclass InvoiceTest {}\n",
    );
    let lenses = pairing_lenses(LARAVEL_COMPOSER, &[INVOICE, test], INVOICE.0, "Tests:");
    assert_eq!(
        lenses,
        vec![(
            "Tests: InvoiceTest".to_string(),
            vec![(test.0.to_string(), 7)],
            3
        )]
    );
}

#[test]
fn naming_pairs_nothing_outside_autoload_dev() {
    // Tests mapped under `autoload` are indistinguishable from source, so
    // only coverage metadata links them.
    let composer = r#"{ "autoload": { "psr-4": { "App\\": "app/", "Tests\\": "tests/" } } }"#;
    let files = [INVOICE, INVOICE_UNIT_TEST];
    assert!(pairing_lenses(composer, &files, INVOICE.0, "Tests:").is_empty());
    assert!(pairing_lenses(composer, &files, INVOICE_UNIT_TEST.0, "Test subject").is_empty());
}

#[test]
fn test_code_without_a_test_name_pairs_with_nothing() {
    let helper = (
        "tests/Unit/Billing/Invoice.php",
        "<?php\nnamespace Tests\\Unit\\Billing;\n\nclass Invoice {}\n",
    );
    let files = [INVOICE, helper];
    assert!(pairing_lenses(LARAVEL_COMPOSER, &files, helper.0, "Test").is_empty());
}

// ─── Laravel routes ─────────────────────────────────────────────────────────

#[cfg(feature = "laravel")]
const ORDER_CONTROLLER: &str = "\
<?php
namespace App\\Http\\Controllers;

class OrderController {
    public function index(): void {}
    public function show(int $order): void {}
    public function export(): void {}
}
";

#[cfg(feature = "laravel")]
const ORDER_ROUTES: &str = "\
<?php
use App\\Http\\Controllers\\OrderController;
use Illuminate\\Support\\Facades\\Route;

Route::get('/orders', [OrderController::class, 'index'])->name('orders.index');
Route::get('/orders/{order}', [OrderController::class, 'show'])->name('orders.show');
Route::post('/orders/{order}', [OrderController::class, 'show']);
";

/// Each route that reaches a controller method gets a lens above it, with
/// its verb, URI and name, that goes to where the route is registered.  A
/// method no route reaches gets none.
#[cfg(feature = "laravel")]
#[tokio::test]
async fn controller_methods_list_the_routes_that_reach_them() {
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Http/Controllers/OrderController.php", ORDER_CONTROLLER),
            ("routes/web.php", ORDER_ROUTES),
        ],
        "src/Http/Controllers/OrderController.php",
    )
    .await;

    // Before the workspace is indexed, the routes are not looked for.
    let lenses = get_code_lenses(&backend, uri.as_str(), ORDER_CONTROLLER);
    assert!(
        !lens_titles(&lenses)
            .iter()
            .any(|title| title.contains("/orders")),
        "got: {:?}",
        lens_titles(&lenses)
    );

    warm_workspace_index(&backend, &uri, Position::new(3, 7)).await;
    let lenses = get_code_lenses(&backend, uri.as_str(), ORDER_CONTROLLER);
    let route_lenses: Vec<(u32, &str, &Command)> = lenses
        .iter()
        .filter_map(|lens| {
            let command = lens.command.as_ref()?;
            (command.title.starts_with("GET") || command.title.starts_with("POST")).then_some((
                lens.range.start.line,
                command.title.as_str(),
                command,
            ))
        })
        .collect();
    let titles: Vec<(u32, &str)> = route_lenses
        .iter()
        .map(|(line, title, _)| (*line, *title))
        .collect();
    assert_eq!(
        titles,
        vec![
            (4, "GET /orders · orders.index"),
            (5, "GET /orders/{order} · orders.show"),
            (5, "POST /orders/{order}"),
        ]
    );

    let arguments = route_lenses[1].2.arguments.as_ref().expect("arguments");
    assert!(
        arguments[0]
            .as_str()
            .is_some_and(|target| target.ends_with("/routes/web.php")),
        "the lens should go to the routes file, got: {arguments:?}"
    );
    assert_eq!(
        arguments[1],
        serde_json::json!({ "line": 5, "character": 0 })
    );
}

/// A promoted property whose only other spelling is a label at a constructor
/// call is not a symbol nothing uses: the label counts, both as a candidate
/// (so the lens is offered at all) and in the resolved title.
#[tokio::test]
async fn a_promoted_property_lens_counts_the_labels_that_fill_it() {
    let class = "<?php\nnamespace App;\nclass Field\n{\n    public function __construct(public string $name = '') {}\n}\n";
    let usage =
        "<?php\nnamespace App;\nfunction make(): Field {\n    return new Field(name: 'x');\n}\n";
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[("src/Field.php", class), ("src/make.php", usage)],
    );
    let uri = Uri::from_file_path(dir.path().join("src/Field.php")).unwrap();
    open_php(&backend, &uri, class).await;
    warm_workspace_index(&backend, &uri, Position::new(4, 46)).await;

    assert_eq!(
        resolved_reference_title(&backend, &uri, 4).await.as_deref(),
        Some("1 reference"),
        "the label at the constructor call is the property's one reference"
    );
}

/// The lenses of the Blade template at `relative`, with the workspace
/// indexed so reference counts are known.
async fn blade_template_lenses(
    backend: &phpantom_lsp::Backend,
    relative: &str,
) -> (Uri, Vec<CodeLens>) {
    let uri = crate::common::open_blade_template(backend, relative).await;
    warm_workspace_index(backend, &uri, Position::new(0, 0)).await;
    let lenses = backend
        .code_lens(CodeLensParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap()
        .unwrap_or_default();
    (uri, lenses)
}

/// A function a template declares gets its lens on the template line that
/// declares it, listing the calls at their template positions, and the
/// wrapper the lowering puts the template's body in gets none.
#[cfg(feature = "laravel")]
#[tokio::test]
async fn blade_template_lenses_sit_on_the_template_lines() {
    let template = "<div>\n    <p>Hello</p>\n</div>\n@php\n    function format_price(int $cents): string { return ''; }\n@endphp\n<span>{{ format_price(100) }}</span>\n";
    let (backend, _dir) = create_psr4_workspace(
        crate::common::BLADE_COMPONENT_COMPOSER,
        &[("resources/views/price.blade.php", template)],
    );
    let (uri, lenses) = blade_template_lenses(&backend, "resources/views/price.blade.php").await;

    assert_eq!(
        lenses
            .iter()
            .map(|lens| lens.range.start.line)
            .collect::<Vec<_>>(),
        vec![4],
        "only the declared function gets a lens, on its own line: {lenses:?}"
    );
    let resolved = backend
        .code_lens_resolve(lenses[0].clone())
        .await
        .unwrap()
        .command
        .expect("the reference lens should resolve");
    assert_eq!(resolved.title, "1 reference");
    let arguments = resolved.arguments.expect("showReferences arguments");
    assert_eq!(
        serde_json::from_value::<Position>(arguments[1].clone())
            .unwrap()
            .line,
        4,
        "the list opens at the declaration in the template"
    );
    let locations: Vec<Location> = serde_json::from_value(arguments[2].clone()).unwrap();
    assert_eq!(
        locations
            .iter()
            .map(|location| (location.uri == uri, location.range.start))
            .collect::<Vec<_>>(),
        vec![(true, Position::new(6, 9))],
        "the call is listed at its template position"
    );
}

/// The class a Livewire view's body is wrapped in, and the method holding
/// it, are the lowering's, so the view gets no lens for them.
#[tokio::test]
async fn livewire_view_gets_no_lens_for_its_synthesized_scope() {
    let (backend, _dir) = create_psr4_workspace(
        crate::common::BLADE_COMPONENT_COMPOSER,
        &[
            (
                "stubs/Livewire/Component.php",
                crate::common::LIVEWIRE_COMPONENT_STUB,
            ),
            (
                "app/Livewire/Counter.php",
                "<?php\nnamespace App\\Livewire;\nuse Livewire\\Component;\nclass Counter extends Component {\n    public int $count = 0;\n    public function render() {}\n}\n",
            ),
            (
                "resources/views/livewire/counter.blade.php",
                "<div>\n    <h1>Counter</h1>\n    {{ $count }}\n</div>\n",
            ),
        ],
    );
    let (_uri, lenses) =
        blade_template_lenses(&backend, "resources/views/livewire/counter.blade.php").await;
    assert!(lenses.is_empty(), "unexpected lenses: {lenses:?}");
}
