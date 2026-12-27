//! Function names held in strings where PHP expects a callable: they go to
//! the function, list among its references, follow a rename, are checked,
//! and complete.

use crate::common::{
    apply_edits, collect_diagnostics_with, completion_response, create_psr4_workspace,
    create_test_backend_with_full_stubs, edits_for_uri, message_text, open_document, position_in,
    rename, response_items, uri_for,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "autoload": { "psr-4": { "App\\": "src/" } }
}"#;

const FUNCTIONS_PATH: &str = "src/functions.php";
const FUNCTIONS: &str = r#"<?php
namespace App;

function format_price(int $cents): string { return (string) $cents; }

function sort_with(array $rows, callable $compare): array { return $rows; }

final class Sorter
{
    public static function compare(int $a, int $b): int { return $a <=> $b; }
    public static function create(): self { return new self(); }
    public function count(): int { return 0; }
}
"#;

const GLOBAL_PATH: &str = "src/global.php";
const GLOBAL: &str = r#"<?php
function by_name(array $a, array $b): int { return 0; }
"#;

const USES_PATH: &str = "src/Report.php";
const USES: &str = r#"<?php
namespace App;

final class Report
{
    public function run(array $prices, array $rows): void
    {
        $labels = array_map('App\format_price', $prices);
        $label = call_user_func('\App\format_price', 3);
        $closure = \Closure::fromCallable("App\\format_price");
        usort($rows, 'by_name');
        usort($rows, callback: 'App\format_price');
        $known = is_callable('App\format_price');
        $data = 'format_price';
        $text = sprintf('App\format_price', 1);
    }
}
"#;

/// A workspace holding `files`, every one of them open.
async fn workspace(files: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let (backend, dir) = create_psr4_workspace(COMPOSER, files);
    for (path, content) in files {
        open_document(&backend, &uri_for(&dir, path), "php", content).await;
    }
    (backend, dir)
}

async fn site() -> (Backend, tempfile::TempDir) {
    workspace(&[
        (FUNCTIONS_PATH, FUNCTIONS),
        (GLOBAL_PATH, GLOBAL),
        (USES_PATH, USES),
    ])
    .await
}

fn text_position(uri: &Uri, position: Position) -> TextDocumentPositionParams {
    TextDocumentPositionParams {
        text_document: TextDocumentIdentifier { uri: uri.clone() },
        position,
    }
}

/// The lines the definitions at `position` land on, with their files.
async fn definitions(backend: &Backend, uri: &Uri, position: Position) -> Vec<(Uri, u32)> {
    let response = backend
        .goto_definition(DefinitionParams {
            text_document_position_params: text_position(uri, position),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap();
    match response {
        None => Vec::new(),
        Some(DefinitionResponse::Definition(Definition::Location(location))) => vec![location],
        Some(DefinitionResponse::Definition(Definition::LocationList(locations))) => locations,
        Some(DefinitionResponse::DefinitionLinkList(_)) => panic!("unexpected location links"),
    }
    .into_iter()
    .map(|location| (location.uri, location.range.start.line))
    .collect()
}

/// The `(line, start character)` of each reference to the name at
/// `position`, in `in_uri`.
async fn references_in(
    backend: &Backend,
    uri: &Uri,
    position: Position,
    in_uri: &Uri,
) -> Vec<(u32, u32)> {
    let mut found: Vec<(u32, u32)> = backend
        .references(ReferenceParams {
            text_document_position_params: text_position(uri, position),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
            context: ReferenceContext {
                include_declaration: false,
            },
        })
        .await
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .filter(|location| &location.uri == in_uri)
        .map(|location| (location.range.start.line, location.range.start.character))
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn a_callable_string_goes_to_the_function_it_names() {
    let (backend, dir) = site().await;
    let uses = uri_for(&dir, USES_PATH);
    let functions = uri_for(&dir, FUNCTIONS_PATH);
    for (needle, inside) in [
        ("'App\\format_price', $prices", 6),
        ("'\\App\\format_price', 3", 6),
        ("\"App\\\\format_price\"", 8),
        ("callback: 'App\\format_price'", 16),
    ] {
        let found = definitions(&backend, &uses, position_in(USES, needle, inside)).await;
        assert_eq!(found, vec![(functions.clone(), 3)], "{needle}");
    }
    let found = definitions(&backend, &uses, position_in(USES, "'by_name'", 3)).await;
    assert_eq!(found, vec![(uri_for(&dir, GLOBAL_PATH), 1)]);
}

#[tokio::test]
async fn a_string_no_callable_parameter_takes_names_nothing() {
    let (backend, dir) = site().await;
    let uses = uri_for(&dir, USES_PATH);
    for needle in ["'format_price';", "'App\\format_price', 1"] {
        let found = definitions(&backend, &uses, position_in(USES, needle, 6)).await;
        assert!(found.is_empty(), "{needle}: {found:?}");
    }
}

#[tokio::test]
async fn the_references_of_a_function_list_the_callable_strings_naming_it() {
    let (backend, dir) = site().await;
    let uses = uri_for(&dir, USES_PATH);
    let functions = uri_for(&dir, FUNCTIONS_PATH);
    let found = references_in(
        &backend,
        &functions,
        position_in(FUNCTIONS, "format_price(int", 2),
        &uses,
    )
    .await;
    assert_eq!(found, vec![(7, 29), (8, 33), (9, 43), (11, 32), (12, 30)]);
}

#[tokio::test]
async fn renaming_a_function_rewrites_the_callable_strings_naming_it() {
    let (backend, dir) = site().await;
    let uses = uri_for(&dir, USES_PATH);
    let functions = uri_for(&dir, FUNCTIONS_PATH);
    let position = position_in(FUNCTIONS, "format_price(int", 2);
    let edit = rename(
        &backend,
        &functions,
        position.line,
        position.character,
        "price_label",
    )
    .await
    .expect("a rename edit");
    let renamed = apply_edits(USES, &edits_for_uri(&edit, &uses));
    let expected = USES
        .replace("'App\\format_price'", "'App\\price_label'")
        .replace("'\\App\\format_price'", "'\\App\\price_label'")
        .replace("\"App\\\\format_price\"", "\"App\\\\price_label\"")
        .replace(
            "sprintf('App\\price_label', 1)",
            "sprintf('App\\format_price', 1)",
        );
    assert_eq!(renamed, expected);
}

#[test]
fn a_callable_string_naming_no_function_is_reported() {
    let php = r#"<?php
function by_name(array $a, array $b): int { return 0; }
function run(array $rows): void {
    usort($rows, 'by_name');
    usort($rows, 'by_title');
    if (is_callable('by_plugin')) {}
    $data = 'by_author';
}
"#;
    let diagnostics = collect_diagnostics_with(
        &Backend::new_test(),
        php,
        Backend::collect_unknown_function_diagnostics,
    );
    let messages: Vec<&str> = diagnostics
        .iter()
        .map(|d| message_text(&d.message))
        .filter(|m| m.contains("by_"))
        .collect();
    assert_eq!(messages, vec!["Function by_title() not found"]);
}

/// `is_callable()` only asks about the function, so a deprecated one is not
/// used there, while `usort()` calls it.
#[test]
fn asking_whether_a_deprecated_function_is_callable_is_no_use_of_it() {
    let php = r#"<?php
/** @deprecated */
function by_name(array $a, array $b): int { return 0; }
function run(array $rows): void {
    if (is_callable('by_name')) {
        usort($rows, 'by_name');
    }
}
"#;
    let diagnostics = collect_diagnostics_with(
        &Backend::new_test(),
        php,
        Backend::collect_deprecated_diagnostics,
    );
    let lines: Vec<u32> = diagnostics.iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, vec![5]);
}

#[cfg(feature = "wordpress")]
#[test]
fn a_callback_wordpress_only_compares_may_name_no_function() {
    let php = r#"<?php
remove_action('woocommerce_before_main_content', 'woocommerce_output_content_wrapper', 10);
remove_filter('the_content', 'acme_missing_filter');
if (has_action('init', 'acme_missing_boot')) {}
has_filter('the_title', 'acme_missing_title');
add_action('init', 'acme_missing_hooked');
"#;
    let diagnostics = collect_diagnostics_with(
        &Backend::new_test(),
        php,
        Backend::collect_unknown_function_diagnostics,
    );
    let messages: Vec<&str> = diagnostics
        .iter()
        .map(|d| message_text(&d.message))
        .filter(|m| m.contains("woocommerce_") || m.contains("acme_"))
        .collect();
    assert_eq!(messages, vec!["Function acme_missing_hooked() not found"]);
}

/// The labels the completion at `inside` bytes into `needle` offers, and
/// the text each one writes.
async fn completions(
    backend: &Backend,
    uri: &Uri,
    content: &str,
    needle: &str,
    inside: usize,
) -> Vec<(String, String)> {
    let position = position_in(content, needle, inside);
    let response = completion_response(backend, uri, position.line, position.character, None).await;
    response_items(response)
        .unwrap_or_default()
        .into_iter()
        .map(|item| {
            let written = match item.text_edit {
                Some(CompletionItemTextEdit::TextEdit(edit)) => edit.new_text,
                _ => item.insert_text.unwrap_or_else(|| item.label.clone()),
            };
            (item.label, written)
        })
        .collect()
}

#[tokio::test]
async fn a_string_a_callable_parameter_takes_completes_the_functions() {
    const COMPLETES_PATH: &str = "src/Completes.php";
    const COMPLETES: &str = r#"<?php
namespace App;

function run(array $rows): void {
    sort_with($rows, 'format_p');
    sort_with($rows, "App\\for");
    sort_with($rows, 'App\Sorter::c');
    sort_with($rows, 'by_n');
    [new Sorter(), 'c'];
}
"#;
    let (backend, dir) = workspace(&[
        (FUNCTIONS_PATH, FUNCTIONS),
        (GLOBAL_PATH, GLOBAL),
        (COMPLETES_PATH, COMPLETES),
    ])
    .await;
    let uri = uri_for(&dir, COMPLETES_PATH);

    let found = completions(&backend, &uri, COMPLETES, "format_p'", 8).await;
    assert!(
        found
            .iter()
            .any(|(_, written)| written == "App\\format_price"),
        "{found:?}"
    );
    let found = completions(&backend, &uri, COMPLETES, "App\\\\for\"", 8).await;
    assert!(
        found
            .iter()
            .any(|(_, written)| written == "App\\\\format_price"),
        "{found:?}"
    );
    let found = completions(&backend, &uri, COMPLETES, "by_n'", 4).await;
    assert!(
        found.iter().any(|(_, written)| written == "by_name"),
        "{found:?}"
    );

    // A callable string calls the method statically.
    let found = completions(&backend, &uri, COMPLETES, "Sorter::c'", 9).await;
    let methods: Vec<&str> = found.iter().map(|(_, written)| written.as_str()).collect();
    assert!(methods.contains(&"compare"), "{methods:?}");
    assert!(methods.contains(&"create"), "{methods:?}");
    assert!(!methods.contains(&"count"), "{methods:?}");

    // An array callable calls it on the instance.
    let found = completions(&backend, &uri, COMPLETES, "c'];", 1).await;
    let methods: Vec<&str> = found.iter().map(|(_, written)| written.as_str()).collect();
    assert!(methods.contains(&"count"), "{methods:?}");
}

/// An argument passed by name fills the parameter of that name, wherever it
/// is written.
#[tokio::test]
async fn a_named_argument_completes_for_the_parameter_it_names() {
    const NAMED_PATH: &str = "src/Named.php";
    const NAMED: &str = r#"<?php
namespace App;

function labelled(string $label, callable $compare): void {}

final class Listing
{
    public function __construct(callable $compare, string $label = '') {}
    /** @param callable|string $key */
    public function by($key): void {}
}

final class Column
{
    /** @param callable|string $key */
    public function __construct($key) {}
}

function named(array $rows, Listing $listing, bool $flag): void {
    sort_with($rows, compare: 'by_n1');
    sort_with(compare: 'by_n2', rows: $rows);
    labelled(compare: 'by_n3', label: '');
    new Listing(label: '', compare: 'by_n4');
    new Listing('by_n5');
    labelled('', label: 'by_x1');
    new Listing(label: 'by_x2');
    sort_with($rows, missing: 'by_x3');
    sort_with($rows, $flag ? FLAG : 'by_x4');
    $listing->by(key: 'by_x5');
    new Column('by_x6');
}
"#;
    let content = NAMED.replace(['1', '2', '3', '4', '5', '6'], "");
    let (backend, dir) = workspace(&[
        (FUNCTIONS_PATH, FUNCTIONS),
        (GLOBAL_PATH, GLOBAL),
        (NAMED_PATH, &content),
    ])
    .await;
    let uri = uri_for(&dir, NAMED_PATH);

    for (needle, completes) in [
        ("sort_with($rows, compare: 'by_n", true),
        ("sort_with(compare: 'by_n", true),
        ("labelled(compare: 'by_n", true),
        ("new Listing(label: '', compare: 'by_n", true),
        ("new Listing('by_n", true),
        ("labelled('', label: 'by_", false),
        ("new Listing(label: 'by_", false),
        ("missing: 'by_", false),
        ("FLAG : 'by_", false),
        ("by(key: 'by_", false),
        ("new Column('by_", false),
    ] {
        let found = completions(&backend, &uri, &content, needle, needle.len()).await;
        assert_eq!(
            found.iter().any(|(_, written)| written == "by_name"),
            completes,
            "{needle}: {found:?}"
        );
    }
}

/// The key of `sortBy('name')` is no function, and neither is the URL given
/// to `curl_setopt()`: the menu opened on the opening quote.
#[tokio::test]
async fn a_parameter_that_takes_plain_text_as_well_completes_no_function() {
    const PAGE_PATH: &str = "src/Page.php";
    const PAGE: &str = r#"<?php
namespace App;

/** @template TValue */
final class Items
{
    /** @param (callable(mixed, int): mixed)|string|null $callback */
    public function sortBy($callback): static { return $this; }

    /** @param callable|non-empty-string $key */
    public static function keyed($key): static { return new static(); }

    /** @param TValue|(callable(TValue): bool) $value */
    public function search($value): int { return 0; }

    /** @param callable|null $callback */
    public function each($callback): static { return $this; }
}

/** @param mixed|callable $value */
function set_option(int $option, mixed $value): void {}

/** @param callable|string|array $callback */
function remove_hook(string $name, $callback): void {}

/** @param Items<string> $items */
function page(Items $items): void {
    $items->sortBy('');
    $items->sortBy('by_n');
    $items->sortBy('App\Sorter::c');
    set_option(1, '');
    set_option(2, 'by_na');
    remove_hook('init', 'by_nam');
    Items::keyed('by_');
    $items->search('b');
    $items->each('by_name');
}
"#;
    let (backend, dir) = workspace(&[
        (FUNCTIONS_PATH, FUNCTIONS),
        (GLOBAL_PATH, GLOBAL),
        (PAGE_PATH, PAGE),
    ])
    .await;
    let uri = uri_for(&dir, PAGE_PATH);

    for (needle, inside) in [
        ("sortBy('')", 8),
        ("by_n'", 4),
        ("set_option(1, '')", 15),
        ("by_na'", 5),
        ("by_');", 3),
        ("'b');", 2),
    ] {
        let found = completions(&backend, &uri, PAGE, needle, inside).await;
        assert!(found.is_empty(), "{needle}: {found:?}");
    }
    let found = completions(&backend, &uri, PAGE, "Sorter::c'", 9).await;
    let labels: Vec<_> = found.iter().map(|(label, _)| label.as_str()).collect();
    assert!(
        labels.iter().any(|label| label.starts_with("create")),
        "{labels:?}"
    );

    // What such a function takes besides a callable is still a name, and a
    // method that takes no other string takes one too.
    for (needle, inside) in [("init', 'by_nam')", 14), ("by_name')", 7)] {
        let found = completions(&backend, &uri, PAGE, needle, inside).await;
        assert!(
            found.iter().any(|(_, written)| written == "by_name"),
            "{needle}: {found:?}"
        );
    }
}

/// `is_callable()` takes any value, as `curl_setopt()` does, but a string
/// given to it names a function.
#[tokio::test]
async fn is_callable_completes_the_functions_and_curl_setopt_none() {
    const PHP: &str = r#"<?php
function by_name(array $a, array $b): int { return 0; }
function run(CurlHandle $curl): void {
    is_callable('by_n');
    curl_setopt($curl, CURLOPT_URL, 'by_na');
    array_map('by_nam', []);
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri: Uri = "file:///page.php".parse().unwrap();
    open_document(&backend, &uri, "php", PHP).await;
    for (needle, inside, names_function) in [
        ("by_n'", 4, true),
        ("by_na'", 5, false),
        ("by_nam'", 6, true),
    ] {
        let found = completions(&backend, &uri, PHP, needle, inside).await;
        assert_eq!(
            found.iter().any(|(_, written)| written == "by_name"),
            names_function,
            "{needle}: {found:?}"
        );
    }
}

#[cfg(feature = "wordpress")]
#[tokio::test]
async fn a_wordpress_callback_goes_to_the_function_it_names() {
    const PLUGIN_PATH: &str = "src/plugin.php";
    const PLUGIN: &str = r#"<?php
function acme_boot(): void {}
function acme_can_read(): bool { return true; }
function acme_clean(string $value): string { return $value; }

add_action('init', 'acme_boot');
register_rest_route('acme/v1', '/items', [
    'methods' => 'GET',
    'callback' => 'acme_boot',
    'permission_callback' => 'acme_can_read',
    'args' => ['id' => ['sanitize_callback' => 'acme_clean']],
]);
register_rest_route('acme/v1', '/other', [['callback' => 'acme_boot']]);
add_menu_page('Acme', 'Acme', 'manage_options', 'acme', 'acme_boot');
$label = ['callback' => 'acme_boot'];
"#;
    let (backend, dir) = workspace(&[(PLUGIN_PATH, PLUGIN)]).await;
    let uri = uri_for(&dir, PLUGIN_PATH);
    for (needle, line) in [
        ("'acme_boot');\nregister", 1),
        ("'acme_boot',\n    'perm", 1),
        ("'acme_can_read'", 2),
        ("'acme_clean'", 3),
        ("'acme_boot']]", 1),
        ("'acme_boot');\n$label", 1),
    ] {
        let found = definitions(&backend, &uri, position_in(PLUGIN, needle, 3)).await;
        assert_eq!(found, vec![(uri.clone(), line)], "{needle}");
    }
    let found = definitions(&backend, &uri, position_in(PLUGIN, "'acme_boot'];", 3)).await;
    assert!(found.is_empty(), "{found:?}");
}
