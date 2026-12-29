//! Tests for the service providers of an application's modules.
//!
//! A modular application registers its modules' providers in a loop at run
//! time, so neither `bootstrap/providers.php` nor any `composer.json` names
//! them.  `[laravel.modules] paths` says where the modules are, and what
//! their providers register then resolves like any listed provider's.

use crate::common::{create_psr4_workspace, message_text, open_php_file, workspace_uri};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "laravel/framework": "^11.0" },
    "autoload": { "psr-4": { "App\\": "app/", "Modules\\": "modules/" } }
}"#;

const MODULES_SETTING: &str = "[laravel.modules]\npaths = [\"modules/*\"]\n";

/// Names its resources by a property, the way generated module providers do.
const SHOP_PROVIDER: &str = r#"<?php
namespace Modules\Shop\Providers;

use Illuminate\Support\ServiceProvider;

class ShopServiceProvider extends ServiceProvider
{
    protected string $nameLower = 'shop';

    public function register(): void
    {
        $this->mergeConfigFrom(__DIR__.'/../config/config.php', $this->nameLower);
        $this->loadViewsFrom(__DIR__.'/../resources/views', $this->nameLower);
    }
}
"#;

const PAGE: &str = r#"<?php
namespace App;

class Page
{
    public function show(): void
    {
        config('shop.currency');
        config('shop.curency');
        view('shop::cart');
        view('shop::crat');
    }
}
"#;

fn files<'a>() -> Vec<(&'a str, &'a str)> {
    vec![
        ("bootstrap/providers.php", "<?php\nreturn [];\n"),
        ("config/app.php", "<?php\nreturn ['name' => 'Acme'];\n"),
        (
            "modules/Shop/config/config.php",
            "<?php\nreturn ['currency' => 'EUR'];\n",
        ),
        ("modules/Shop/resources/views/cart.blade.php", "<p></p>\n"),
        ("modules/Shop/Providers/.gitkeep", ""),
        ("app/Page.php", PAGE),
    ]
}

/// The unknown config keys and views reported in `app/Page.php`.
async fn unknown_names(backend: &Backend) -> Vec<String> {
    let uri = open_php_file(backend, "app/Page.php").await;
    let mut diagnostics = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), PAGE, &mut diagnostics);
    diagnostics
        .iter()
        .map(|diagnostic| message_text(&diagnostic.message).to_string())
        .filter(|message| message.starts_with("Unknown"))
        .collect()
}

async fn report_change(backend: &Backend, relative: &str, kind: FileChangeType) {
    backend
        .did_change_watched_files(DidChangeWatchedFilesParams {
            changes: vec![FileEvent {
                uri: workspace_uri(backend, relative),
                kind,
            }],
        })
        .await;
}

const EVERY_NAME: [&str; 4] = [
    "Unknown config key 'shop.currency'",
    "Unknown config key 'shop.curency'",
    "Unknown view 'shop::cart'",
    "Unknown view 'shop::crat'",
];

const TYPOS: [&str; 2] = [
    "Unknown config key 'shop.curency'",
    "Unknown view 'shop::crat'",
];

#[tokio::test]
async fn a_module_provider_registers_its_config_and_views() {
    let mut files = files();
    files.push((
        "modules/Shop/Providers/ShopServiceProvider.php",
        SHOP_PROVIDER,
    ));

    let (backend, _dir) = create_psr4_workspace(COMPOSER, &files);
    backend.initialized(InitializedParams {}).await;
    assert_eq!(unknown_names(&backend).await, EVERY_NAME);

    files.push((".phpantom.toml", MODULES_SETTING));
    let (backend, _dir) = create_psr4_workspace(COMPOSER, &files);
    backend.initialized(InitializedParams {}).await;
    assert_eq!(unknown_names(&backend).await, TYPOS);
}

/// The abstract base a project's module providers extend is registered by
/// nobody, and neither is a trait they share.  Each names its resources by a
/// property only the providers declare, so reading one would leave the whole
/// configuration open.
#[tokio::test]
async fn an_abstract_provider_or_a_trait_registers_nothing() {
    let shared = r#"<?php
namespace Modules\Core\Providers;

trait SharedServiceProvider
{
    public function register(): void
    {
        $this->mergeConfigFrom(__DIR__.'/../config/config.php', $this->nameLower);
    }
}
"#;
    let base = r#"<?php
namespace Modules\Core\Providers;

use Illuminate\Support\ServiceProvider;

abstract class ModuleServiceProvider extends ServiceProvider
{
    protected string $nameLower;

    public function register(): void
    {
        $this->mergeConfigFrom(__DIR__.'/../config/config.php', $this->nameLower);
    }
}
"#;
    let mut files = files();
    files.push(("modules/Core/Providers/ModuleServiceProvider.php", base));
    files.push(("modules/Core/Providers/SharedServiceProvider.php", shared));
    files.push((".phpantom.toml", MODULES_SETTING));

    let (backend, _dir) = create_psr4_workspace(COMPOSER, &files);
    backend.initialized(InitializedParams {}).await;
    assert_eq!(unknown_names(&backend).await, EVERY_NAME);
}

#[tokio::test]
async fn naming_the_module_directories_takes_effect_without_a_restart() {
    let mut files = files();
    files.push((
        "modules/Shop/Providers/ShopServiceProvider.php",
        SHOP_PROVIDER,
    ));
    let (backend, dir) = create_psr4_workspace(COMPOSER, &files);
    backend.initialized(InitializedParams {}).await;

    std::fs::write(dir.path().join(".phpantom.toml"), MODULES_SETTING).unwrap();
    report_change(&backend, ".phpantom.toml", FileChangeType::Created).await;

    assert_eq!(unknown_names(&backend).await, TYPOS);
}

/// A module generated on the command line reaches the editor only as a
/// watched-file event.
#[tokio::test]
async fn a_module_provider_created_on_disk_is_read() {
    let mut files = files();
    files.push((".phpantom.toml", MODULES_SETTING));
    let (backend, dir) = create_psr4_workspace(COMPOSER, &files);
    backend.initialized(InitializedParams {}).await;

    let provider = "modules/Shop/Providers/ShopServiceProvider.php";
    crate::common::write_file_at(dir.path(), provider, SHOP_PROVIDER);
    report_change(&backend, provider, FileChangeType::Created).await;

    assert_eq!(unknown_names(&backend).await, TYPOS);
}

/// A provider no scan read becomes one when it stops being abstract.
#[tokio::test]
async fn a_module_provider_made_concrete_on_disk_is_read() {
    let provider = "modules/Shop/Providers/ShopServiceProvider.php";
    let draft = SHOP_PROVIDER.replace(
        "class ShopServiceProvider",
        "abstract class ShopServiceProvider",
    );
    let mut files = files();
    files.push((".phpantom.toml", MODULES_SETTING));
    files.push((provider, &draft));
    let (backend, dir) = create_psr4_workspace(COMPOSER, &files);
    backend.initialized(InitializedParams {}).await;

    report_change(&backend, provider, FileChangeType::Changed).await;
    assert_eq!(unknown_names(&backend).await, EVERY_NAME);

    crate::common::write_file_at(dir.path(), provider, SHOP_PROVIDER);
    report_change(&backend, provider, FileChangeType::Changed).await;
    assert_eq!(unknown_names(&backend).await, TYPOS);
}

/// One written in the editor joins as soon as it parses.
#[tokio::test]
async fn a_module_provider_written_in_the_editor_is_read() {
    let mut files = files();
    files.push((".phpantom.toml", MODULES_SETTING));
    let (backend, _dir) = create_psr4_workspace(COMPOSER, &files);
    backend.initialized(InitializedParams {}).await;

    let uri = workspace_uri(&backend, "modules/Shop/Providers/ShopServiceProvider.php");
    crate::common::open_php(&backend, &uri, SHOP_PROVIDER).await;

    assert_eq!(unknown_names(&backend).await, TYPOS);
}

/// A provider written in the editor joins the macro scan as well, which
/// also reads the classes it imports.
#[tokio::test]
async fn a_module_provider_written_in_the_editor_contributes_the_macros_it_imports() {
    let helper = r#"<?php
namespace Modules\Shop;

use Illuminate\Support\Str;

class Macros
{
    public static function register(): void
    {
        Str::macro('shopSlug', fn (): string => 'shop');
    }
}
"#;
    let provider = r#"<?php
namespace Modules\Shop\Providers;

use Illuminate\Support\ServiceProvider;
use Modules\Shop\Macros;

class ShopServiceProvider extends ServiceProvider
{
    public function boot(): void
    {
        Macros::register();
    }
}
"#;
    let page = r#"<?php
use Illuminate\Support\Str;

Str::shopSlug();
Str::shopSlgu();
"#;
    let mut files = files();
    files.push((".phpantom.toml", MODULES_SETTING));
    files.push(("modules/Shop/Macros.php", helper));
    files.push((
        "vendor/illuminate/Str.php",
        "<?php\nnamespace Illuminate\\Support;\nclass Str {}\n",
    ));
    let composer = COMPOSER.replace(
        r#""App\\": "app/""#,
        r#""App\\": "app/", "Illuminate\\Support\\": "vendor/illuminate/""#,
    );
    let (backend, _dir) = create_psr4_workspace(&composer, &files);
    backend.initialized(InitializedParams {}).await;

    let uri = workspace_uri(&backend, "modules/Shop/Providers/ShopServiceProvider.php");
    crate::common::open_php(&backend, &uri, provider).await;

    let page_uri = workspace_uri(&backend, "page.php");
    crate::common::open_php(&backend, &page_uri, page).await;
    let mut diagnostics = Vec::new();
    backend.collect_slow_diagnostics(page_uri.as_str(), page, &mut diagnostics);
    let messages: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| message_text(&diagnostic.message).to_string())
        .collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("shopSlgu"), "{messages:?}");
}
