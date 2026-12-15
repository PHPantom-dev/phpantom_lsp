//! Integration tests for Laravel route controller method resolution.
//!
//! Tests go-to-definition, completion, and references for method-name
//! strings inside `Route::controller(X::class)->group(fn(){…})`.

use crate::common::{
    complete_at, create_test_backend, find_references, goto_definition_at, open_php,
};
use tower_lsp_server::gen_lsp_types::*;

// ─── Helpers ────────────────────────────────────────────────────────────────

async fn goto_def(
    backend: &phpantom_lsp::Backend,
    uri: &Uri,
    line: u32,
    character: u32,
) -> Option<DefinitionResponse> {
    goto_definition_at(backend, uri, line, character).await
}

fn method_labels(items: &[CompletionItem]) -> Vec<String> {
    items
        .iter()
        .filter(|i| i.kind == Some(CompletionItemKind::Method))
        .filter_map(|i| i.filter_text.clone())
        .collect()
}

// ─── Go-to-definition ───────────────────────────────────────────────────────

#[tokio::test]
async fn goto_definition_controller_method_in_group() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///routes.php").unwrap();
    let text = concat!(
        "<?php\n",                                                             // 0
        "class WorkItemController {\n",                                        // 1
        "    public function cancel() {}\n",                                   // 2
        "    public function complete() {}\n",                                 // 3
        "}\n",                                                                 // 4
        "\n",                                                                  // 5
        "Route::controller(WorkItemController::class)->group(function () {\n", // 6
        "    Route::patch('cancel', 'cancel');\n",                             // 7
        "});\n",                                                               // 8
    );
    open_php(&backend, &uri, text).await;

    // Click on 'cancel' (the method name) on line 7.
    let line_text = text.lines().nth(7).unwrap();
    let cancel_pos = line_text.rfind("cancel')").unwrap() as u32;
    let result = goto_def(&backend, &uri, 7, cancel_pos + 1).await;
    assert!(
        result.is_some(),
        "Should resolve 'cancel' to WorkItemController::cancel()"
    );
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "cancel() is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn goto_definition_chained_route_with_name() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///routes_chained.php").unwrap();
    let text = concat!(
        "<?php\n",                                                       // 0
        "class MyController {\n",                                        // 1
        "    public function store() {}\n",                              // 2
        "}\n",                                                           // 3
        "\n",                                                            // 4
        "Route::controller(MyController::class)->group(function () {\n", // 5
        "    Route::post('store', 'store')->name('store');\n",           // 6
        "});\n",                                                         // 7
    );
    open_php(&backend, &uri, text).await;

    let line_text = text.lines().nth(6).unwrap();
    let store_pos = line_text.find("'store')->name").unwrap() as u32 + 1;
    let result = goto_def(&backend, &uri, 6, store_pos).await;
    assert!(
        result.is_some(),
        "Should resolve 'store' even when chained with ->name()"
    );
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.range.start.line, 2);
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn goto_definition_controller_after_prefix() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///routes_prefix.php").unwrap();
    let text = concat!(
        "<?php\n",                                                                          // 0
        "class ItemController {\n",                                                         // 1
        "    public function show() {}\n",                                                  // 2
        "}\n",                                                                              // 3
        "\n",                                                                               // 4
        "Route::prefix('items')->controller(ItemController::class)->group(function () {\n", // 5
        "    Route::get('/{id}', 'show');\n",                                               // 6
        "});\n",                                                                            // 7
    );
    open_php(&backend, &uri, text).await;

    let line_text = text.lines().nth(6).unwrap();
    let show_pos = line_text.find("show").unwrap() as u32;
    let result = goto_def(&backend, &uri, 6, show_pos + 1).await;
    assert!(
        result.is_some(),
        "Should resolve 'show' when ->controller() follows ->prefix()"
    );
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.range.start.line, 2);
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Completion ─────────────────────────────────────────────────────────────

#[tokio::test]
async fn completes_controller_methods_in_group() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///routes_complete.php").unwrap();
    let text = concat!(
        "<?php\n",                                                         // 0
        "class TaskController {\n",                                        // 1
        "    public function index() {}\n",                                // 2
        "    public function store() {}\n",                                // 3
        "    public function destroy() {}\n",                              // 4
        "}\n",                                                             // 5
        "\n",                                                              // 6
        "Route::controller(TaskController::class)->group(function () {\n", // 7
        "    Route::get('/', '');\n",                                      // 8
        "});\n",                                                           // 9
    );
    let line = 8u32;
    let line_text = text.lines().nth(line as usize).unwrap();
    let col = line_text.find("'');").unwrap() as u32 + 1; // inside empty ''

    let items = complete_at(&backend, &uri, text, line, col).await;
    let labels = method_labels(&items);
    assert!(
        labels.contains(&"index".to_string()),
        "Should offer 'index'; got: {:?}",
        labels
    );
    assert!(
        labels.contains(&"store".to_string()),
        "Should offer 'store'; got: {:?}",
        labels
    );
    assert!(
        labels.contains(&"destroy".to_string()),
        "Should offer 'destroy'; got: {:?}",
        labels
    );
}

#[tokio::test]
async fn completion_filters_by_prefix() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///routes_filter.php").unwrap();
    let text = concat!(
        "<?php\n",                                                        // 0
        "class ApiController {\n",                                        // 1
        "    public function start() {}\n",                               // 2
        "    public function stop() {}\n",                                // 3
        "    public function index() {}\n",                               // 4
        "}\n",                                                            // 5
        "\n",                                                             // 6
        "Route::controller(ApiController::class)->group(function () {\n", // 7
        "    Route::patch('start', 'st');\n",                             // 8
        "});\n",                                                          // 9
    );
    let line = 8u32;
    let line_text = text.lines().nth(line as usize).unwrap();
    let col = line_text.find("st')").unwrap() as u32 + 2; // after "st"

    let items = complete_at(&backend, &uri, text, line, col).await;
    let labels = method_labels(&items);
    assert!(
        labels.contains(&"start".to_string()),
        "Should offer 'start'; got: {:?}",
        labels
    );
    assert!(
        labels.contains(&"stop".to_string()),
        "Should offer 'stop'; got: {:?}",
        labels
    );
    assert!(
        !labels.contains(&"index".to_string()),
        "'index' should be filtered out by prefix 'st'; got: {:?}",
        labels
    );
}

#[tokio::test]
async fn completion_inserts_plain_method_name() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///routes_insert.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Ctrl {\n",
        "    public function doWork() {}\n",
        "}\n",
        "\n",
        "Route::controller(Ctrl::class)->group(function () {\n",
        "    Route::post('work', '');\n",
        "});\n",
    );
    let line = 6u32;
    let line_text = text.lines().nth(line as usize).unwrap();
    let col = line_text.find("'');").unwrap() as u32 + 1;

    let items = complete_at(&backend, &uri, text, line, col).await;
    let item = items
        .iter()
        .find(|i| i.filter_text.as_deref() == Some("doWork"));
    assert!(item.is_some(), "Should offer doWork");
    let item = item.unwrap();
    // insert_text should be the plain name, not a snippet.
    assert_eq!(
        item.insert_text.as_deref(),
        Some("doWork"),
        "Should insert plain method name, not a snippet"
    );
    assert!(
        item.insert_text_format.is_none(),
        "Should not have snippet format"
    );
}

#[tokio::test]
async fn no_completion_outside_controller_group() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///routes_no_ctrl.php").unwrap();
    let text = concat!("<?php\n", "Route::get('/', '');\n",);
    let line = 1u32;
    let line_text = text.lines().nth(line as usize).unwrap();
    let col = line_text.find("'');").unwrap() as u32 + 1;

    let items = complete_at(&backend, &uri, text, line, col).await;
    assert!(
        items.is_empty(),
        "Should not offer completions outside a controller group; got: {:?}",
        items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );
}

// ─── Find references ────────────────────────────────────────────────────────

#[tokio::test]
async fn references_on_a_controller_method_include_its_group_route() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///routes_refs.php").unwrap();
    let text = concat!(
        "<?php\n",                                                         // 0
        "class PostController {\n",                                        // 1
        "    public function index() {}\n",                                // 2
        "    public function show() {}\n",                                 // 3
        "}\n",                                                             // 4
        "\n",                                                              // 5
        "Route::controller(PostController::class)->group(function () {\n", // 6
        "    Route::get('/posts', 'index');\n",                            // 7
        "    Route::get('/posts/{post}', 'show');\n",                      // 8
        "});\n",                                                           // 9
    );
    open_php(&backend, &uri, text).await;

    let character = text.lines().nth(2).unwrap().find("index").unwrap() as u32 + 1;
    let found = find_references(&backend, &uri, Position::new(2, character), false).await;
    let lines: Vec<u32> = found.iter().map(|l| l.range.start.line).collect();
    assert_eq!(lines, vec![7], "{found:?}");
}

// ── Legacy `Controller@method` action strings ──────────────────────────────

use crate::common::{
    APP_PSR4_COMPOSER, LARAVEL_APP_COMPOSER, create_initialized_psr4_workspace,
    definition_locations, edits_for_uri, line_char_of, messages_with_code, position_after, rename,
    workspace_uri,
};

const PROBE_CONTROLLER_PATH: &str = "app/Http/Controllers/ProbeController.php";
const PROBE_CONTROLLER: &str = r"<?php
namespace App\Http\Controllers;
class ProbeController
{
    public function show() {}
    public function index() {}
}
";

/// A Laravel workspace with a probe controller and `routes/web.php` holding
/// `routes`, opened on the routes file.
async fn action_workspace(routes: &str) -> (phpantom_lsp::Backend, tempfile::TempDir, Uri) {
    let files = [
        (PROBE_CONTROLLER_PATH, PROBE_CONTROLLER),
        ("routes/web.php", routes),
    ];
    create_initialized_psr4_workspace(LARAVEL_APP_COMPOSER, &files, "routes/web.php").await
}

/// Go-to-definition from the method half of a string action lands on the
/// controller method.
#[tokio::test]
async fn goto_method_half_of_a_string_action() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].uri, workspace_uri(&backend, PROBE_CONTROLLER_PATH));
    assert_eq!(found[0].range.start.line, 4);
}

/// A group's namespace prefixes the class half, so a short controller name
/// resolves the way Laravel reads it.
#[tokio::test]
async fn goto_through_a_namespace_group() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::group(['namespace' => 'App\\Http\\Controllers'], function () {\n    Route::get('/a', 'ProbeController@show');\n});\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].uri, workspace_uri(&backend, PROBE_CONTROLLER_PATH));
    assert_eq!(found[0].range.start.line, 4);
}

/// A method the controller does not declare is reported.
#[tokio::test]
async fn unknown_method_in_a_string_action_is_reported() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@missing');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), routes, &mut diags);
    let messages = messages_with_code(&diags, "unknown_member");
    assert!(
        messages
            .iter()
            .any(|m| m.contains("ProbeController::missing()")),
        "{messages:?}"
    );
}

/// Find-references on the method reaches the string action that names it.
#[tokio::test]
async fn references_include_the_string_action() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found = find_references(&backend, &uri, pos, true).await;
    assert!(
        found
            .iter()
            .any(|l| l.uri == workspace_uri(&backend, PROBE_CONTROLLER_PATH)),
        "{found:?}"
    );
}

/// Named arguments reach the action whichever order they appear in.
#[tokio::test]
async fn goto_through_named_arguments() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get(action: 'App\\Http\\Controllers\\ProbeController@show', uri: '/a');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].range.start.line, 4);
}

/// Top-level `$router->get(…)` in a routes file reads as a registration.
#[tokio::test]
async fn goto_through_the_router_variable() {
    let routes = "<?php\n$router->get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].range.start.line, 4);
}

/// The router taken from the container registers, as it does for the
/// route index.
#[tokio::test]
async fn goto_through_a_router_from_the_container() {
    let routes =
        "<?php\napp('router')->get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].range.start.line, 4);
}

/// An aliased facade import is recognised.
#[tokio::test]
async fn goto_through_an_aliased_facade() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route as R;\nR::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].range.start.line, 4);
}

/// A data string whose method half is not an identifier names no method.
#[tokio::test]
async fn a_data_string_with_an_at_sign_is_not_an_action() {
    let routes =
        "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'user@example.com');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@example");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}

#[tokio::test]
async fn rename_tracks_the_router_through_callbacks_and_rebindings() {
    let routes = r#"<?php
use Illuminate\Support\Facades\Route;
Route::namespace('App\Http\Controllers')->group([
    'first' => fn ($a) => $a->group([], fn () => null),
    'next' => fn ($b) => $b->get('/second', 'ProbeController@show'),
]);
Route::group(['namespace' => 'App\Http\Controllers'], function ($r) {
    $r = $r->group([], fn () => null);
    $r->get('/valid', 'ProbeController@show');
    foreach ([new Other()] as $r) {
        $r->get('/data', 'ProbeController@show');
    }
});
Route::group([], function ($r) {
    [$r] = [new Other()];
    $r->get('/data', 'App\Http\Controllers\ProbeController@show');
});
Route::group([], function ($r) {
    (function () use (&$r) { $r = new Other(); })();
    $r->get('/data', 'App\Http\Controllers\ProbeController@show');
});
Route::get('/wrapper', [Other::class, 'get'])->getController()->get('/data', 'App\Http\Controllers\ProbeController@show');
"#;
    let (backend, _dir, uri) = action_workspace(routes).await;
    let ctl = workspace_uri(&backend, PROBE_CONTROLLER_PATH);
    let edit = rename(&backend, &ctl, 4, 22, "display").await.unwrap();
    let mut lines: Vec<_> = edits_for_uri(&edit, &uri)
        .iter()
        .map(|e| e.range.start.line)
        .collect();
    lines.sort_unstable();
    assert_eq!(lines, [4, 8]);
    let pos = position_after(routes, "ProbeController@sh");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    assert_eq!(method_labels(&items), ["show"]);
}

/// Only a literal `@` provides a separator the editor can target.
#[tokio::test]
async fn an_escape_produced_at_sign_is_not_an_action() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', \"App\\\\Http\\\\Controllers\\\\ProbeController\\x40show\");\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "x40");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}

/// A bare global `Route` alias yields to a real global class of that name:
/// the action span stays dormant while the class exists.
#[tokio::test]
async fn bare_alias_action_is_dormant_under_a_global_route_class() {
    let routes = "<?php\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let files = [
        (PROBE_CONTROLLER_PATH, PROBE_CONTROLLER),
        ("app/Route.php", "<?php\nclass Route {}\n"),
        ("routes/web.php", routes),
    ];
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(LARAVEL_APP_COMPOSER, &files, "routes/web.php").await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(
        found.is_empty(),
        "bare-alias span should be dormant: {found:?}"
    );
}

/// An imported facade is unambiguous even when a global `Route` class exists.
#[tokio::test]
async fn imported_facade_action_survives_a_global_route_class() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let files = [
        (PROBE_CONTROLLER_PATH, PROBE_CONTROLLER),
        ("app/Route.php", "<?php\nclass Route {}\n"),
        ("routes/web.php", routes),
    ];
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(LARAVEL_APP_COMPOSER, &files, "routes/web.php").await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].range.start.line, 4);
}

/// A group opened through the bare alias carries its dependency to the
/// registrations inside, even ones written through an imported facade.
#[tokio::test]
async fn bare_alias_group_dependency_reaches_inner_registrations() {
    let routes = "<?php\nRoute::group(['namespace' => 'App\\Http\\Controllers'], function () {\n    \\Illuminate\\Support\\Facades\\Route::get('/a', 'ProbeController@show');\n});\n";
    let files = [
        (PROBE_CONTROLLER_PATH, PROBE_CONTROLLER),
        ("app/Route.php", "<?php\nclass Route {}\n"),
        ("routes/web.php", routes),
    ];
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(LARAVEL_APP_COMPOSER, &files, "routes/web.php").await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(
        found.is_empty(),
        "inherited dependency should hold: {found:?}"
    );
}

/// The action span follows a global `Route` class declared and withdrawn in
/// another file, without editing the routes file.
#[tokio::test]
async fn string_action_follows_the_global_route_class_lifecycle() {
    let routes = "<?php\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "active before shadow");

    let shadow_uri = workspace_uri(&backend, "app/Route.php");
    open_php(&backend, &shadow_uri, "<?php\nclass Route {}\n").await;
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "dormant under shadow: {found:?}");

    open_php(&backend, &shadow_uri, "<?php\n").await;
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "active after withdrawal: {found:?}");
}

// ── Completion after `@` in a string action ────────────────────────────────

/// Completion after `@` offers the controller's methods.
#[tokio::test]
async fn completion_after_at_offers_controller_methods() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "ProbeController@");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
    assert!(labels.contains(&"index".to_string()), "{labels:?}");
}

/// A typed method prefix filters the offerings.
#[tokio::test]
async fn completion_after_at_filters_by_prefix() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@sh');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
    assert!(!labels.contains(&"index".to_string()), "{labels:?}");
}

/// A namespace group resolves the short controller name for completion.
#[tokio::test]
async fn completion_through_a_namespace_group() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::group(['namespace' => 'App\\Http\\Controllers'], function () {\n    Route::get('/a', 'ProbeController@');\n});\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "ProbeController@");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
}

/// Named arguments reach the action for completion too.
#[tokio::test]
async fn completion_through_named_arguments() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get(action: 'App\\Http\\Controllers\\ProbeController@', uri: '/a');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "ProbeController@");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
}

/// Top-level `$router->get(…)` completes after `@`.
#[tokio::test]
async fn completion_through_the_router_variable() {
    let routes = "<?php\n$router->get('/a', 'App\\Http\\Controllers\\ProbeController@');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "ProbeController@");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
}

/// An aliased facade import completes after `@`.
#[tokio::test]
async fn completion_through_an_aliased_facade() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route as R;\nR::get('/a', 'App\\Http\\Controllers\\ProbeController@');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "ProbeController@");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
}

/// `match` passes its action third; completion still reaches it.
#[tokio::test]
async fn completion_through_match() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::match(['get', 'post'], '/a', 'App\\Http\\Controllers\\ProbeController@');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "ProbeController@");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
}

/// A bare alias yields to a real global `Route` class: no completion.
#[tokio::test]
async fn completion_dormant_under_a_global_route_class() {
    let routes = "<?php\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@');\n";
    let files = [
        (PROBE_CONTROLLER_PATH, PROBE_CONTROLLER),
        ("app/Route.php", "<?php\nclass Route {}\n"),
        ("routes/web.php", routes),
    ];
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(LARAVEL_APP_COMPOSER, &files, "routes/web.php").await;
    let pos = position_after(routes, "ProbeController@");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    assert!(method_labels(&items).is_empty(), "{items:?}");
}

/// An imported facade completes even when a global `Route` class exists.
#[tokio::test]
async fn completion_survives_a_global_route_class_when_imported() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@');\n";
    let files = [
        (PROBE_CONTROLLER_PATH, PROBE_CONTROLLER),
        ("app/Route.php", "<?php\nclass Route {}\n"),
        ("routes/web.php", routes),
    ];
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(LARAVEL_APP_COMPOSER, &files, "routes/web.php").await;
    let pos = position_after(routes, "ProbeController@");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
}

/// The cursor in the class half (before `@`) offers nothing here.
#[tokio::test]
async fn completion_before_at_offers_nothing() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "Probe");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    assert!(method_labels(&items).is_empty(), "{items:?}");
}

/// A function parameter named `$router` is not the routes-file router: the
/// function introduces a fresh scope, so its registration names no method.
#[tokio::test]
async fn a_function_parameter_named_router_is_not_the_router() {
    let routes = "<?php\nfunction local(App\\Other $router) {\n    $router->get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n}\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}

/// A nested closure parameter shadows the group's router variable.
#[tokio::test]
async fn a_shadowing_closure_parameter_is_not_the_router() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::group(['namespace' => 'App\\Http\\Controllers'], function ($r) {\n    $f = function (App\\Other $r) {\n        return $r->get('/a', 'ProbeController@show');\n    };\n});\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}

/// Reassigning the router variable kills its binding.
#[tokio::test]
async fn a_reassigned_router_variable_is_not_the_router() {
    let routes = "<?php\n$router = new Other();\n$router->get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}

/// A `use ($r)` capture carries the group's router binding into the closure.
#[tokio::test]
async fn use_capture_of_the_router_resolves() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::group(['namespace' => 'App\\Http\\Controllers'], function ($r) {\n    Route::group([], function () use ($r) {\n        $r->get('/a', 'ProbeController@show');\n    });\n});\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].range.start.line, 4);
}

/// Attributes that cannot be read statically leave relative actions unresolved.
#[tokio::test]
async fn unknowable_attributes_skip_relative_actions() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\n$attrs = ['namespace' => 'Admin'];\nRoute::group($attrs, function () {\n    Route::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n});\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}

/// A short class name with no same-file group namespace names no method,
/// even when a global class of that name exists.
#[tokio::test]
async fn a_short_action_without_a_group_names_no_method() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'ProbeController@show');\n";
    let files = [
        (PROBE_CONTROLLER_PATH, PROBE_CONTROLLER),
        (
            "app/Global.php",
            "<?php\nclass ProbeController { public function show() {} }\n",
        ),
        ("routes/web.php", routes),
    ];
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(LARAVEL_APP_COMPOSER, &files, "routes/web.php").await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}

/// A `['uses' => 'Controller@method']` array action resolves like the direct
/// string form.
#[tokio::test]
async fn uses_array_string_action_resolves() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::group(['namespace' => 'App\\Http\\Controllers'], function () {\n    Route::get('/a', ['uses' => 'ProbeController@show']);\n});\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].range.start.line, 4);
}

/// A macro body invoked outside its declaration group does not inherit the
/// declaration-site namespace.
#[tokio::test]
async fn macro_body_invoked_outside_its_group_names_no_method() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::group(['namespace' => 'App\\Http\\Controllers'], function () {\n    Route::macro('note', function () {\n        $this->get('/a', 'ProbeController@show');\n    });\n});\nRoute::note();\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}

/// A registrar chain ending in `->fallback()` registers no action.
#[tokio::test]
async fn registrar_fallback_names_no_method() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::prefix('edge')->fallback('App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}

/// An array of arrow-function group bodies is walked per closure.
#[tokio::test]
async fn array_of_arrow_group_bodies_resolve() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::namespace('App\\Http\\Controllers')->group([fn ($r) => $r->get('/a', 'ProbeController@show')]);\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].range.start.line, 4);
}

/// An escape-encoded method half is referenced over its raw source text, while
/// the decoded name still resolves to the controller method.
#[tokio::test]
async fn escaped_method_half_references_span_the_raw_source() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', \"App\\\\Http\\\\Controllers\\\\ProbeController@sh\\x6fw\");\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found = find_references(&backend, &uri, pos, true).await;
    let routes_hit = found
        .iter()
        .find(|l| l.uri == uri)
        .expect("a references hit in the routes file");
    let line = routes
        .lines()
        .nth(routes_hit.range.start.line as usize)
        .unwrap();
    let raw =
        &line[routes_hit.range.start.character as usize..routes_hit.range.end.character as usize];
    assert_eq!(raw, "sh\\x6fw", "{raw:?}");
}

/// A `use ($r)` capture offers the controller's methods, agreeing with goto.
#[tokio::test]
async fn completion_through_use_capture() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::group(['namespace' => 'App\\Http\\Controllers'], function ($r) {\n    Route::group([], function () use ($r) {\n        $r->get('/a', 'ProbeController@show');\n    });\n});\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
}

/// A function parameter named `$router` is not the router: no completion.
#[tokio::test]
async fn completion_in_a_function_parameter_scope_offers_nothing() {
    let routes = "<?php\nfunction local(App\\Other $router) {\n    $router->get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n}\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    assert!(method_labels(&items).is_empty(), "{items:?}");
}

/// An unclosed action literal at EOF still offers the controller's methods.
#[tokio::test]
async fn completion_on_an_unclosed_literal() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@sh";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    let labels = method_labels(&items);
    assert!(labels.contains(&"show".to_string()), "{labels:?}");
}

/// A project without Laravel offers no route-action completion.
#[tokio::test]
async fn completion_in_a_plain_project_offers_nothing() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let files = [
        (PROBE_CONTROLLER_PATH, PROBE_CONTROLLER),
        ("routes/web.php", routes),
    ];
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(APP_PSR4_COMPOSER, &files, "routes/web.php").await;
    let pos = position_after(routes, "@sh");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    assert!(method_labels(&items).is_empty(), "{items:?}");
}

/// Both spellings call the same method, so both must follow its rename.
#[tokio::test]
async fn rename_updates_plain_and_escaped_actions_together() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/regular', 'App\\Http\\Controllers\\ProbeController@show');\nRoute::get('/escaped', \"App\\\\Http\\\\Controllers\\\\ProbeController@sh\\x6fw\");\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let (line, character) = line_char_of(PROBE_CONTROLLER, "function show");
    let ctl_uri = workspace_uri(&backend, PROBE_CONTROLLER_PATH);
    let edit = rename(&backend, &ctl_uri, line, character + 9, "display")
        .await
        .expect("rename produced an edit");
    let edits = edits_for_uri(&edit, &uri);
    assert_eq!(edits.len(), 2, "{edits:?}");
    for (line, raw) in [(2, "show"), (3, r"sh\x6fw")] {
        let edit = edits.iter().find(|e| e.range.start.line == line).unwrap();
        assert_eq!(edit.new_text, "display");
        let source = routes.lines().nth(line as usize).unwrap();
        assert_eq!(
            &source[edit.range.start.character as usize..edit.range.end.character as usize],
            raw
        );
    }
}

/// Reassigning the router variable kills completion too, not only goto.
#[tokio::test]
async fn completion_after_reassigning_the_router_offers_nothing() {
    let routes = "<?php\n$router = new Other();\n$router->get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    assert!(method_labels(&items).is_empty(), "{items:?}");
}

/// The cursor in a closed URI argument that happens to contain `@` is not an
/// action: the unclosed-literal recovery must not fire on it.
#[tokio::test]
async fn completion_in_a_uri_argument_offers_nothing() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('App\\Http\\Controllers\\ProbeController@', 'Other\\Handler@index');\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "ProbeController@");
    let items = complete_at(&backend, &uri, routes, pos.line, pos.character).await;
    assert!(method_labels(&items).is_empty(), "{items:?}");
}

#[tokio::test]
async fn completion_while_typing_an_action_uses_its_argument_and_group() {
    for (call, tail) in [
        ("get(action: '", ""),
        ("get('/x', ['uses' => '", ""),
        ("get('/x', '", "\n// More routes\n"),
        ("get('/x', '", "\nRoute::get('/next', fn () => null);"),
    ] {
        let routes = format!(
            "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::{call}App\\Http\\Controllers\\ProbeController@sh{tail}"
        );
        let (backend, _dir, uri) = action_workspace(&routes).await;
        let pos = position_after(&routes, "@sh");
        let items = complete_at(&backend, &uri, &routes, pos.line, pos.character).await;
        assert_eq!(method_labels(&items), ["show"], "{routes}");
    }
}

#[tokio::test]
async fn overridden_uses_and_unrelated_arguments_are_not_controller_references() {
    let routes = r#"<?php
use Illuminate\Support\Facades\Route;
Route::group(["name\x73pace" => 'App\Http\Controllers'], function () {
    Route::get('/a', ['uses' => 'ProbeController@show', ...$options]);
    Route::get('/b', ['uses' => 'ProbeController@show', $key => 'ProbeController@index']);
    Route::get('/c', [...$options, "u\x73es" => 'ProbeController@show']);
});
Route::group(['namespace' => 'Admin', 'metadata' => [
    'child' => Route::get('/before', 'App\Http\Controllers\ProbeController@show'),
]], fn () => null);
Route::namespace('')->group(fn () => Route::get('/empty', 'App\Http\Controllers\ProbeController@show'));
"#;
    let (backend, _dir, uri) = action_workspace(routes).await;
    let ctl = workspace_uri(&backend, PROBE_CONTROLLER_PATH);
    let mut lines: Vec<_> = find_references(&backend, &ctl, Position::new(4, 22), false)
        .await
        .into_iter()
        .filter(|hit| hit.uri == uri)
        .map(|hit| hit.range.start.line)
        .collect();
    lines.sort_unstable();
    assert_eq!(lines, [5, 8, 10]);
}

#[tokio::test]
async fn rename_follows_the_last_macro_body_and_decoded_class_name() {
    let routes = r#"<?php
use Illuminate\Support\Facades\Route;
Route::macro('catalog', function () { $this->get('/old', "App\\Http\\Controllers\\ProbeControlle\u{72}@show"); });
Route::macro('catalog', function () { $this->get('/active', "App\\Http\\Controllers\\ProbeControlle\u{72}@show"); });
Route::catalog();
"#;
    let (backend, _dir, uri) = action_workspace(routes).await;
    let ctl = workspace_uri(&backend, PROBE_CONTROLLER_PATH);
    let edit = rename(&backend, &ctl, 4, 22, "display").await.unwrap();
    let edits = edits_for_uri(&edit, &uri);
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].range.start.line, 3);
    assert_eq!(edits[0].new_text, "display");
}

#[tokio::test]
async fn shared_macro_action_has_no_single_rename_target_in_either_call_order() {
    let direct = r"Route::prefix('app')->namespace('App\Http\Controllers')->group(fn () => Route::orders());";
    let indirect = r"Route::prefix('other')->namespace('Other')->group(fn () => Route::section());";
    for (first, second) in [(indirect, direct), (direct, indirect)] {
        let routes = format!(
            r"<?php
use Illuminate\Support\Facades\Route;
Route::macro('orders', function () {{ $this->get('/list', 'ProbeController@show'); }});
Route::macro('section', function () {{ $this->orders(); }});
{first}
{second}
"
        );
        let other = PROBE_CONTROLLER.replace(r"App\Http\Controllers", "Other");
        let files = [
            (PROBE_CONTROLLER_PATH, PROBE_CONTROLLER),
            ("app/Other/ProbeController.php", other.as_str()),
            ("routes/web.php", routes.as_str()),
        ];
        let (backend, _dir, uri) =
            create_initialized_psr4_workspace(LARAVEL_APP_COMPOSER, &files, "routes/web.php").await;
        let pos = position_after(&routes, "@sh");
        let found =
            definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
        assert!(found.is_empty(), "{routes}: {found:?}");
        assert!(
            method_labels(&complete_at(&backend, &uri, &routes, pos.line, pos.character).await)
                .is_empty()
        );
        for path in [PROBE_CONTROLLER_PATH, "app/Other/ProbeController.php"] {
            let controller = workspace_uri(&backend, path);
            let result =
                crate::common::rename_result(&backend, &controller, 4, 22, "display").await;
            assert!(result.is_err(), "{path}: {result:?}");
        }
    }
}

#[tokio::test]
async fn nested_macros_use_the_callers_namespace() {
    let routes = r#"<?php
use Illuminate\Support\Facades\Route;
Route::macro('orders', function () {
    $this->get('/list', 'Controllers\ProbeController@show');
});
Route::macro('section', function () { $this->orders(); });
Route::namespace('App\Http')->group(fn () => Route::section());
"#;
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].uri, workspace_uri(&backend, PROBE_CONTROLLER_PATH));
}

#[tokio::test]
async fn deferred_callbacks_do_not_run_at_declaration_time() {
    let routes = r#"<?php
use Illuminate\Support\Facades\Route;
Route::namespace('App\Http')->group((function ($r) {
    $change = function () use (&$r) { $r = new Other(); };
    $r->get('/valid', ('Controllers\ProbeController@show'));
    $later = fn () => $r->get('/unknown', 'Controllers\ProbeController@show');
}));
"#;
    let (backend, _dir, uri) = action_workspace(routes).await;
    let ctl = workspace_uri(&backend, PROBE_CONTROLLER_PATH);
    let found = find_references(&backend, &ctl, Position::new(4, 22), false).await;
    let lines: Vec<_> = found
        .iter()
        .filter(|hit| hit.uri == uri)
        .map(|hit| hit.range.start.line)
        .collect();
    assert_eq!(lines, [4]);
}

#[tokio::test]
async fn php_method_names_complete_and_resolve_after_non_ascii_text() {
    let routes = "<?php\r\nuse Illuminate\\Support\\Facades\\Route;\r\nRoute::get('/🍞', 'App\\Http\\Controllers\\ProbeController@éclair');\r\n";
    let controller = PROBE_CONTROLLER.replace("show", "éclair");
    let files = [
        (PROBE_CONTROLLER_PATH, controller.as_str()),
        ("routes/web.php", routes),
    ];
    let (backend, _dir, uri) =
        create_initialized_psr4_workspace(LARAVEL_APP_COMPOSER, &files, "routes/web.php").await;
    let line = routes.lines().nth(2).unwrap();
    let col = line.split_once('é').unwrap().0.encode_utf16().count() as u32 + 1;
    let items = complete_at(&backend, &uri, routes, 2, col).await;
    assert_eq!(method_labels(&items), ["éclair"]);
    let found = definition_locations(goto_definition_at(&backend, &uri, 2, col).await);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].range.start.line, 4);
}

/// A spread into the group attributes may set the namespace, so relative
/// actions under it name no method.
#[tokio::test]
async fn spread_attributes_make_the_namespace_unknowable() {
    let routes = "<?php\nuse Illuminate\\Support\\Facades\\Route;\n$attrs = ['namespace' => 'Admin'];\nRoute::group([...$attrs], function () {\n    Route::get('/a', 'App\\Http\\Controllers\\ProbeController@show');\n});\n";
    let (backend, _dir, uri) = action_workspace(routes).await;
    let pos = position_after(routes, "@sh");
    let found =
        definition_locations(goto_definition_at(&backend, &uri, pos.line, pos.character).await);
    assert!(found.is_empty(), "{found:?}");
}
