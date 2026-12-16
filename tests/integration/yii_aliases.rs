//! Yii path aliases: the `@name` any string starts with navigates to the
//! configuration that declares it, completes from the declared names, and
//! the rest of the string links to the file or directory it names.
use crate::common::{
    completion_response, hover_response, hover_text, initialize_with_options, open_document,
    position_in, response_labels, text_document_position, uri_for,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": {
        "yiisoft/aliases": "^3.0",
        "yiisoft/yii-view-renderer": "^7.0"
    },
    "autoload": { "psr-4": { "App\\": "src/" } }
}"#;

const ALIASES_PHP: &str = r#"<?php
return [
    '@root' => dirname(__DIR__, 2),
    '@views' => '@root/resources/views',
    '@runtime' => '@root/runtime',
    '@baseUrl' => '/',
];
"#;

const PARAMS_PHP: &str = r#"<?php
return [
    'yiisoft/aliases' => [
        'aliases' => require __DIR__ . '/aliases.php',
    ],
];
"#;

const ASSET_PHP: &str = r#"<?php
namespace App\Web;

final class Asset
{
    public ?string $sourcePath = '@views/blog';
    public ?string $card = '@views/blog/_card.php';
    public ?string $missing = '@runtime/missing';
    public ?string $url = '@baseUrl/favicon.svg';
    public ?string $plain = '@views';

    public function logs(object $aliases): string
    {
        return $aliases->get('@runtime/logs');
    }
}
"#;

fn files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("composer.json", COMPOSER),
        ("config/common/aliases.php", ALIASES_PHP),
        ("config/common/params.php", PARAMS_PHP),
        ("src/Web/Asset.php", ASSET_PHP),
        ("resources/views/blog/_card.php", "<article></article>\n"),
        ("runtime/logs/.gitkeep", ""),
    ]
}

/// A session over the workspace with `open` open.
async fn workspace(open: &[&str]) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    for (path, content) in files() {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, content).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    for path in open {
        open_document(&backend, &uri_for(&dir, path), "php", content_of(path)).await;
    }
    (backend, dir)
}

fn content_of(path: &str) -> &'static str {
    files()
        .into_iter()
        .find(|(file, _)| *file == path)
        .unwrap()
        .1
}

async fn definitions(backend: &Backend, uri: &Uri, position: Position) -> Vec<Location> {
    let response = backend
        .goto_definition(DefinitionParams {
            text_document_position_params: text_document_position(uri, position),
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
}

async fn references(
    backend: &Backend,
    uri: &Uri,
    position: Position,
    include_declaration: bool,
) -> Vec<(String, Position)> {
    let mut found: Vec<(String, Position)> = backend
        .references(ReferenceParams {
            text_document_position_params: text_document_position(uri, position),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
            context: ReferenceContext {
                include_declaration,
            },
        })
        .await
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|location| (location.uri.to_string(), location.range.start))
        .collect();
    found.sort_by_key(|(uri, position)| (uri.clone(), position.line, position.character));
    found
}

#[tokio::test]
async fn an_alias_in_any_string_goes_to_its_declaration() {
    let (backend, dir) = workspace(&["src/Web/Asset.php", "config/common/aliases.php"]).await;
    let aliases = uri_for(&dir, "config/common/aliases.php");
    for (file, needle, alias) in [
        ("src/Web/Asset.php", "'@views/blog'", "'@views'"),
        ("src/Web/Asset.php", "'@runtime/logs'", "'@runtime'"),
        ("src/Web/Asset.php", "'@views'", "'@views'"),
        ("config/common/aliases.php", "'@root/runtime'", "'@root'"),
    ] {
        let found = definitions(
            &backend,
            &uri_for(&dir, file),
            position_in(content_of(file), needle, 3),
        )
        .await;
        let start = position_in(ALIASES_PHP, alias, 1);
        let end = position_in(ALIASES_PHP, alias, alias.len() - 1);
        assert_eq!(
            found,
            vec![Location {
                uri: aliases.clone(),
                range: Range { start, end },
            }],
            "for {needle} in {file}"
        );
    }

    // The path after the alias is not the alias: it goes to the file it
    // names, and a directory is no location a client can open.
    let found = definitions(
        &backend,
        &uri_for(&dir, "src/Web/Asset.php"),
        position_in(ASSET_PHP, "'@views/blog'", 9),
    )
    .await;
    assert!(found.is_empty(), "{found:?}");
    let found = definitions(
        &backend,
        &uri_for(&dir, "src/Web/Asset.php"),
        position_in(ASSET_PHP, "'@views/blog/_card.php'", 15),
    )
    .await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0]
            .uri
            .to_file_path()
            .unwrap()
            .ends_with("resources/views/blog/_card.php"),
        "{found:?}"
    );
}

#[tokio::test]
async fn an_alias_lists_the_strings_that_name_it() {
    let (backend, dir) = workspace(&["src/Web/Asset.php"]).await;
    let asset = uri_for(&dir, "src/Web/Asset.php").to_string();
    let aliases = uri_for(&dir, "config/common/aliases.php").to_string();
    let at = |file: &str, content: &str, needle: &str| {
        (file.to_string(), position_in(content, needle, 1))
    };

    let uri = uri_for(&dir, "src/Web/Asset.php");
    let position = position_in(ASSET_PHP, "'@runtime/logs'", 2);
    assert_eq!(
        references(&backend, &uri, position, true).await,
        vec![
            at(&aliases, ALIASES_PHP, "'@runtime'"),
            at(&asset, ASSET_PHP, "'@runtime/missing'"),
            at(&asset, ASSET_PHP, "'@runtime/logs'"),
        ]
    );
    assert_eq!(
        references(&backend, &uri, position, false).await,
        vec![
            at(&asset, ASSET_PHP, "'@runtime/missing'"),
            at(&asset, ASSET_PHP, "'@runtime/logs'"),
        ]
    );
}

#[tokio::test]
async fn alias_names_complete_in_any_string() {
    let (backend, dir) = workspace(&[]).await;
    let content = "<?php\nfinal class Paths {\n    public string $path = '@';\n    public function a(object $aliases): string { return $aliases->get('@vi'); }\n}\n";
    let uri = uri_for(&dir, "src/Paths.php");
    open_document(&backend, &uri, "php", content).await;
    for needle in ["'@", "get('@vi"] {
        let position = position_in(content, needle, needle.len());
        let labels = response_labels(
            completion_response(&backend, &uri, position.line, position.character, None).await,
        );
        assert_eq!(
            labels,
            vec!["@baseUrl", "@root", "@runtime", "@views"],
            "for {needle}"
        );
    }
}

#[tokio::test]
async fn hovering_an_alias_shows_its_path() {
    let (backend, dir) = workspace(&["src/Web/Asset.php"]).await;
    let uri = uri_for(&dir, "src/Web/Asset.php");
    let position = position_in(ASSET_PHP, "'@views/blog'", 2);
    let hover = hover_response(&backend, &uri, position.line, position.character)
        .await
        .expect("a hover");
    let markup = hover_text(&hover);
    assert!(markup.contains("**Alias** `@views`"), "{markup}");
    assert!(
        markup.contains("`@root/resources/views`, which is `resources/views`"),
        "{markup}"
    );

    // Yii drops the separator a path ends in, which leaves nothing of a
    // URL alias declared as `/`, so the path is shown as written.
    let position = position_in(ASSET_PHP, "'@baseUrl/favicon.svg'", 2);
    let hover = hover_response(&backend, &uri, position.line, position.character)
        .await
        .expect("a hover");
    let markup = hover_text(&hover);
    assert!(markup.contains("**Alias** `@baseUrl`\n\n`/`"), "{markup}");
}

#[tokio::test]
async fn an_alias_declared_from_concatenated_strings_is_one_path() {
    let dir = tempfile::tempdir().unwrap();
    for (path, content) in files() {
        let content = if path == "config/common/aliases.php" {
            content.replace("'@root/resources/views'", "'@root/' . 'resources/views'")
        } else {
            content.to_string()
        };
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, content).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    let uri = uri_for(&dir, "src/Web/Asset.php");
    open_document(&backend, &uri, "php", ASSET_PHP).await;

    let position = position_in(ASSET_PHP, "'@views/blog'", 2);
    let hover = hover_response(&backend, &uri, position.line, position.character)
        .await
        .expect("a hover");
    let markup = hover_text(&hover);
    assert!(
        markup.contains("`@root/resources/views`, which is `resources/views`"),
        "{markup}"
    );
}

#[tokio::test]
async fn the_path_after_an_alias_links_to_what_it_names() {
    let (backend, dir) = workspace(&["src/Web/Asset.php"]).await;
    let root = dir.path();
    let uri = uri_for(&dir, "src/Web/Asset.php");
    let links = backend
        .handle_document_link(uri.as_str(), ASSET_PHP)
        .unwrap_or_default();
    let found: Vec<(Position, Position, Uri)> = links
        .into_iter()
        .map(|link| (link.range.start, link.range.end, link.target.unwrap()))
        .collect();
    let range = |needle: &str| {
        (
            position_in(ASSET_PHP, needle, 0),
            position_in(ASSET_PHP, needle, needle.len() - 1),
        )
    };
    let link = |needle: &str, target: &str| {
        let (start, end) = range(needle);
        (start, end, Uri::from_file_path(root.join(target)).unwrap())
    };
    assert_eq!(
        found,
        vec![
            link("/blog'", "resources/views/blog"),
            link("/blog/_card.php'", "resources/views/blog/_card.php"),
            link("/logs'", "runtime/logs"),
        ]
    );
}

#[tokio::test]
async fn an_alias_is_a_workspace_symbol_at_its_declaration() {
    let (backend, dir) = workspace(&[]).await;
    let aliases = uri_for(&dir, "config/common/aliases.php");
    for query in ["@views", "views", "VIEWS"] {
        let found: Vec<(String, Location)> = backend
            .handle_workspace_symbol(query)
            .unwrap_or_default()
            .into_iter()
            .filter(|symbol| symbol.base_symbol_information.name.starts_with('@'))
            .map(|symbol| (symbol.base_symbol_information.name, symbol.location))
            .collect();
        let start = position_in(ALIASES_PHP, "'@views'", 1);
        assert_eq!(
            found,
            vec![(
                "@views".to_string(),
                Location {
                    uri: aliases.clone(),
                    range: Range { start, end: start },
                }
            )],
            "for {query}"
        );
    }
}

/// A session whose client folds part of a line and shows collapsed text
/// when `collapsed_text` is set, and folds whole lines only otherwise.
async fn folding_workspace(collapsed_text: bool) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    for (path, content) in files() {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, content).unwrap();
    }
    let backend = Backend::new_test();
    #[allow(deprecated)] // `root_uri` is what this generation of clients sends
    let params = InitializeParams {
        root_uri: Some(Uri::from_file_path(dir.path()).unwrap()),
        capabilities: ClientCapabilities {
            text_document: Some(TextDocumentClientCapabilities {
                folding_range: Some(FoldingRangeClientCapabilities {
                    line_folding_only: Some(!collapsed_text),
                    folding_range: Some(ClientFoldingRangeOptions {
                        collapsed_text: Some(true),
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    backend.initialize(params).await.unwrap();
    backend.initialized(InitializedParams {}).await;
    let uri = uri_for(&dir, "src/Web/Asset.php");
    open_document(&backend, &uri, "php", ASSET_PHP).await;
    (backend, dir)
}

#[tokio::test]
async fn an_aliased_path_folds_to_the_path_it_resolves_to() {
    let (backend, dir) = folding_workspace(true).await;
    let uri = uri_for(&dir, "src/Web/Asset.php");
    let found: Vec<(Position, Position, String)> = backend
        .handle_folding_range(uri.as_str(), ASSET_PHP)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|range| {
            Some((
                Position::new(range.start_line, range.start_character?),
                Position::new(range.end_line, range.end_character?),
                range.collapsed_text?,
            ))
        })
        .collect();
    let fold = |needle: &str, shown: &str| {
        (
            position_in(ASSET_PHP, needle, 1),
            position_in(ASSET_PHP, needle, needle.len() - 1),
            shown.to_string(),
        )
    };
    assert_eq!(
        found,
        vec![
            fold("'@views/blog'", "resources/views/blog"),
            fold("'@views/blog/_card.php'", "resources/views/blog/_card.php"),
            fold("'@runtime/missing'", "runtime/missing"),
            fold("'@baseUrl/favicon.svg'", "/favicon.svg"),
            fold("'@views'", "resources/views"),
            fold("'@runtime/logs'", "runtime/logs"),
        ]
    );

    // A client that folds whole lines only gets none of them.
    let (backend, dir) = folding_workspace(false).await;
    let uri = uri_for(&dir, "src/Web/Asset.php");
    let ranges = backend
        .handle_folding_range(uri.as_str(), ASSET_PHP)
        .unwrap_or_default();
    assert!(
        ranges.iter().all(|range| range.collapsed_text.is_none()),
        "{ranges:?}"
    );
}
