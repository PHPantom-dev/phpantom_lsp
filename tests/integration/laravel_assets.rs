//! Asset paths: `asset()` against `public/`, `mix()` against the Mix
//! manifest, and `@vite` and `Vite::asset()` against the source files.

use crate::common::{
    LARAVEL_APP_COMPOSER, complete_labels_at, create_psr4_workspace, definitions_at, hover_on,
    messages_with_code, open_blade_template, open_php_file,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// A controller in `app/` whose one method runs `body`.
fn controller(body: &str) -> String {
    format!(
        "<?php\nnamespace App;\nuse Illuminate\\Support\\Facades\\URL;\nuse Illuminate\\Support\\Facades\\Vite;\nclass PageController {{\n    public function show(): mixed {{\n        {body}\n    }}\n}}\n"
    )
}

/// The messages the slow pass reports on `uri` under `code`.
fn diagnostics(
    backend: &phpantom_lsp::Backend,
    uri: &Uri,
    content: &str,
    code: &str,
) -> Vec<String> {
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut diags);
    messages_with_code(&diags, code)
}

async fn workspace(
    body: &str,
    files: &[(&str, &str)],
) -> (phpantom_lsp::Backend, tempfile::TempDir, Uri, String) {
    let caller = controller(body);
    let mut all = files.to_vec();
    all.push(("app/PageController.php", &caller));
    let (backend, dir) = create_psr4_workspace(LARAVEL_APP_COMPOSER, &all);
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/PageController.php").await;
    (backend, dir, uri, caller)
}

#[tokio::test]
async fn a_missing_public_asset_is_reported() {
    let (backend, _dir, uri, caller) = workspace(
        "asset('css/app.css');\n        secure_asset('/css/app.css?v=2');\n        URL::asset('css/missing.css');\n        url()->asset(secure: true, path: 'js/missing.js');\n        return asset('storage/avatars/1.png');",
        &[("public/css/app.css", "body {}\n")],
    )
    .await;

    assert_eq!(
        diagnostics(&backend, &uri, &caller, "invalid_laravel_asset"),
        vec![
            "Unknown asset 'css/missing.css'".to_string(),
            "Unknown asset 'js/missing.js'".to_string(),
        ]
    );
    let found = definitions_at(&backend, &uri, &caller, "css/app.css").await;
    assert!(
        found
            .iter()
            .any(|l| l.uri.as_str().ends_with("/public/css/app.css")),
        "go-to-definition should open the asset, got {found:?}"
    );
}

#[tokio::test]
async fn a_mix_entry_is_checked_against_the_manifest() {
    let (backend, _dir, uri, caller) = workspace(
        "mix('js/app.js');\n        return mix('js/admin.js');",
        &[
            (
                "public/mix-manifest.json",
                r#"{"\/js\/app.js": "\/js\/app.js?id=1a2b"}"#,
            ),
            ("public/js/app.js", "\n"),
        ],
    )
    .await;

    assert_eq!(
        diagnostics(&backend, &uri, &caller, "invalid_laravel_mix_asset"),
        vec!["Unknown Mix asset 'js/admin.js'".to_string()]
    );
    let found = definitions_at(&backend, &uri, &caller, "js/app.js").await;
    assert!(
        found
            .iter()
            .any(|l| l.uri.as_str().ends_with("/public/js/app.js")),
        "go-to-definition should open the compiled file, got {found:?}"
    );
}

#[tokio::test]
async fn a_vite_entry_point_is_checked_against_the_source_files() {
    let (backend, dir, uri, caller) = workspace(
        "Vite::asset('resources/images/logo.png');\n        return Vite::content('resources/images/missing.svg');",
        &[
            ("vite.config.js", "export default {};\n"),
            ("resources/images/logo.png", ""),
            ("resources/js/app.js", ""),
            (
                "resources/views/layout.blade.php",
                "<head>\n@vite(['resources/js/app.js', 'resources/css/app.css'])\n</head>\n",
            ),
        ],
    )
    .await;

    assert_eq!(
        diagnostics(&backend, &uri, &caller, "invalid_laravel_vite_asset"),
        vec!["Unknown Vite asset 'resources/images/missing.svg'".to_string()]
    );

    let template = open_blade_template(&backend, "resources/views/layout.blade.php").await;
    let content = std::fs::read_to_string(dir.path().join("resources/views/layout.blade.php"))
        .expect("template");
    assert_eq!(
        diagnostics(&backend, &template, &content, "invalid_laravel_vite_asset"),
        vec!["Unknown Vite asset 'resources/css/app.css'".to_string()]
    );
}

#[tokio::test]
async fn asset_paths_complete_a_directory_at_a_time() {
    let content = "<?php\nasset('css/');\n";
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("public/css/app.css", ""),
            ("public/css/admin/theme.css", ""),
            ("public/js/app.js", ""),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = Uri::from_file_path(_dir.path().join("app/usage.php")).unwrap();
    let labels = complete_labels_at(&backend, &uri, content, 1, 11).await;
    assert_eq!(labels, vec!["admin".to_string(), "app.css".to_string()]);
}

#[tokio::test]
async fn mix_entries_complete() {
    let content = "<?php\nmix('');\n";
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[(
            "public/mix-manifest.json",
            r#"{"\/js\/app.js": "\/js\/app.js", "\/css\/app.css": "\/css\/app.css"}"#,
        )],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = Uri::from_file_path(dir.path().join("app/usage.php")).unwrap();

    let entries = complete_labels_at(&backend, &uri, content, 1, 5).await;
    assert_eq!(
        entries,
        vec!["css/app.css".to_string(), "js/app.js".to_string()]
    );
}

#[tokio::test]
async fn typed_url_generators_complete_navigate_and_check_asset_paths() {
    use crate::common::{complete_labels_at_opened, position_after};
    let source = r#"<?php
namespace App;
use Illuminate\Contracts\Routing\UrlGenerator as Url;
class UrlGenerator { public function asset(string $path): string {} }
class Page {
    public function __construct(private Url $url) {}
    public function show(\Illuminate\Routing\UrlGenerator $concrete, UrlGenerator $unrelated): void {
        $this->url->asset('css/app.css');
        $concrete?->secureAsset(path: 'css/missing.css');
        $unrelated->asset('css/ignore.css');
        $this->url->asset($dynamic);
    }
}
"#;
    let (backend, _dir) = create_psr4_workspace(
        r#"{"require":{"laravel/framework":"^13.0"},"autoload":{"psr-4":{"App\\":"app/","Illuminate\\":"framework/"}}}"#,
        &[
            ("app/Page.php", source),
            (
                "framework/Contracts/Routing/UrlGenerator.php",
                "<?php namespace Illuminate\\Contracts\\Routing; interface UrlGenerator { public function asset($path); }",
            ),
            (
                "framework/Routing/UrlGenerator.php",
                "<?php namespace Illuminate\\Routing; class UrlGenerator implements \\Illuminate\\Contracts\\Routing\\UrlGenerator { public function asset($path) {} public function secureAsset($path) {} }",
            ),
            ("public/css/app.css", "body {}"),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/Page.php").await;
    assert_eq!(
        diagnostics(&backend, &uri, source, "invalid_laravel_asset"),
        ["Unknown asset 'css/missing.css'"]
    );
    assert!(
        definitions_at(&backend, &uri, source, "css/app.css")
            .await
            .iter()
            .any(|l| l.uri.as_str().ends_with("/public/css/app.css"))
    );
    assert!(
        hover_on(&backend, &uri, source, "css/app.css")
            .await
            .contains("css/app.css")
    );
    for needle in [
        "$this->url->asset('css/",
        "secureAsset(path: 'css/",
        "$unrelated->asset('css/",
    ] {
        let at = position_after(source, needle);
        let labels = complete_labels_at_opened(&backend, &uri, at.line, at.character).await;
        assert_eq!(
            labels.iter().any(|name| name.ends_with("app.css")),
            !needle.contains("unrelated"),
            "{needle}: {labels:?}"
        );
    }
}
