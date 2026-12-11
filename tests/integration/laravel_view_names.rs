//! View names and the variables a `view()` call hands its template.
//!
//! Cases adapted from laravel-lsp's MIT-licensed test suite.
//!
//! A view name is resolved the way Laravel's `FileViewFinder` resolves it:
//! against every configured view root, with every extension it tries, and,
//! for a `package::name` view, against the directories a service provider
//! registers through `loadViewsFrom()` (the application's published copy
//! under `resources/views/vendor/<package>` first).  The data a call site
//! passes, whichever of `view('x', [...])`, `compact()` or `->with()` spells
//! it, types the template it names.

use crate::common::{
    LARAVEL_APP_COMPOSER, blade_undefined_variables, create_psr4_workspace, definitions_at,
    find_action, find_references, get_code_actions_in_range, markup_hover_at, messages_with_code,
    open_blade_template, open_php_file, position_of, workspace_path,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const ITEM_CLASS: &str =
    "<?php\nnamespace App;\nclass Item { public string $name = ''; public int $price = 0; }\n";

const COUPON_CLASS: &str = "<?php\nnamespace App;\nclass Coupon { public string $code = ''; }\n";

/// An application that also carries a package under `packages/widgets`,
/// autoloaded from the root `composer.json` the way a path package is.
const PACKAGE_COMPOSER: &str = r#"{
    "require": { "laravel/framework": "^11.0" },
    "autoload": { "psr-4": { "App\\": "app/", "Acme\\Widgets\\": "packages/widgets/src/" } }
}"#;

const PACKAGE_PROVIDER_LIST: &str =
    "<?php\nreturn [\n    Acme\\Widgets\\WidgetsServiceProvider::class,\n];\n";

/// A package provider registering its templates under the `widgets`
/// namespace.
const PACKAGE_VIEW_PROVIDER: &str = "\
<?php
namespace Acme\\Widgets;

class WidgetsServiceProvider
{
    public function boot(): void
    {
        $this->loadViewsFrom(__DIR__.'/../resources/views', 'widgets');
    }
}
";

/// A controller class in `app/` whose one method runs `body`.
fn controller(class: &str, body: &str) -> String {
    format!(
        "<?php\nnamespace App;\nclass {class} {{\n    public function show(): mixed {{\n        {body}\n    }}\n}}\n"
    )
}

/// Open every PHP caller in `callers`, then the template at `template`,
/// the order an editor that has the controller open already would use.
async fn open_callers_then_template(
    backend: &phpantom_lsp::Backend,
    callers: &[&str],
    template: &str,
) -> Uri {
    for caller in callers {
        open_php_file(backend, caller).await;
    }
    open_blade_template(backend, template).await
}

/// The `invalid_laravel_view` messages the slow pass reports on `uri`.
fn view_diagnostics(backend: &phpantom_lsp::Backend, uri: &Uri, content: &str) -> Vec<String> {
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut diags);
    messages_with_code(&diags, "invalid_laravel_view")
}

/// The view factory's `exists()` asks whether a template exists, so a name
/// it does not find is the answer rather than a typo.
#[tokio::test]
async fn an_existence_check_does_not_report_its_view() {
    let caller = controller(
        "ThemeController",
        "\\Illuminate\\Support\\Facades\\View::exists('themes.custom');\n        view()->exists('themes.custom');\n        return view('themes.custom');",
    );
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[("app/ThemeController.php", &caller)],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/ThemeController.php").await;

    let messages = view_diagnostics(&backend, &uri, &caller);
    assert_eq!(
        messages.len(),
        1,
        "only the `view()` render is unknown, got {messages:?}"
    );
}

/// `@includeIf` renders nothing when its view does not exist, so a missing
/// one is the point of the directive. `@includeWhen` names its view after
/// the condition, and renders it (throwing when it is missing) whenever
/// the condition holds.
#[tokio::test]
async fn an_include_if_does_not_report_a_missing_view() {
    let template = "@includeIf('partials.optional')\n\
                    @include('partials.missing')\n\
                    @includeWhen(true, 'partials.conditional', [])\n\
                    @includeUnless(false, 'partials.known')\n";
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("resources/views/page.blade.php", template),
            ("resources/views/partials/known.blade.php", "<p></p>\n"),
        ],
    );
    let uri =
        crate::common::open_initialized_blade_template(&backend, "resources/views/page.blade.php")
            .await;
    let virtual_php = backend.blade_virtual_php(uri.as_str()).unwrap();
    assert_eq!(
        view_diagnostics(&backend, &uri, &virtual_php),
        [
            "Unknown view 'partials.missing'",
            "Unknown view 'partials.conditional'",
        ]
    );
}

/// A view argument that chooses between names is checked arm by arm: each
/// literal arm of a ternary, `?:`, `??` or `match`, parenthesised or not,
/// names a view.  An arm with a variable in it names none.
#[tokio::test]
async fn every_literal_arm_of_a_conditional_view_argument_is_a_view_name() {
    let caller = controller(
        "PageController",
        r#"view($this->kind === 'a' ? 'pages.ternary_a' : 'pages.ternary_b');
        view($override ?? 'pages.coalesce');
        view(match ($type) {
            'a' => 'pages.match_a',
            default => 'pages.match_b',
        });
        view($cond ? "pages.{$dynamic}" : 'pages.fallback');
        view($x ?: 'pages.elvis');
        view(($cond ? 'pages.paren_a' : 'pages.paren_b'));
        view(('pages.paren'));
        \Illuminate\Support\Facades\View::make($cond ? 'pages.make_a' : 'pages.make_b');
        return view($cond ? 'pages.known' : 'pages.known');"#,
    );
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/PageController.php", &caller),
            ("resources/views/pages/known.blade.php", "<p></p>\n"),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/PageController.php").await;

    let expected: Vec<String> = [
        "ternary_a",
        "ternary_b",
        "coalesce",
        "match_a",
        "match_b",
        "fallback",
        "elvis",
        "paren_a",
        "paren_b",
        "paren",
        "make_a",
        "make_b",
    ]
    .iter()
    .map(|name| format!("Unknown view 'pages.{name}'"))
    .collect();
    assert_eq!(view_diagnostics(&backend, &uri, &caller), expected);
}

// ─── Resolving a view name ──────────────────────────────────────────────────

/// `FileViewFinder` tries `php` right after `blade.php`, so a plain PHP
/// template is as much a view as a Blade one.
#[tokio::test]
async fn a_plain_php_template_is_a_view() {
    let caller = controller("LegacyController", "return view('legacy.report');");
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/LegacyController.php", &caller),
            (
                "resources/views/legacy/report.php",
                "<p><?= $title ?></p>\n",
            ),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/LegacyController.php").await;

    assert!(
        view_diagnostics(&backend, &uri, &caller).is_empty(),
        "a .php template should satisfy the view name"
    );
    let found = definitions_at(&backend, &uri, &caller, "legacy.report").await;
    assert!(
        found.iter().any(|l| l
            .uri
            .as_str()
            .ends_with("/resources/views/legacy/report.php")),
        "go-to-definition should reach the plain PHP template, got {found:?}"
    );
}

/// A `package::name` view resolves inside the directory the package's
/// provider registered for that namespace, and a name the package does not
/// ship is still reported.
#[tokio::test]
async fn a_package_view_resolves_through_its_registered_namespace() {
    let caller = controller(
        "WidgetController",
        "view('widgets::card');\n        return view('widgets::missing');",
    );
    let (backend, _dir) = create_psr4_workspace(
        PACKAGE_COMPOSER,
        &[
            ("bootstrap/providers.php", PACKAGE_PROVIDER_LIST),
            (
                "packages/widgets/src/WidgetsServiceProvider.php",
                PACKAGE_VIEW_PROVIDER,
            ),
            (
                "packages/widgets/resources/views/card.blade.php",
                "<div class=\"card\"></div>\n",
            ),
            ("app/WidgetController.php", &caller),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/WidgetController.php").await;

    let messages = view_diagnostics(&backend, &uri, &caller);
    assert_eq!(
        messages.len(),
        1,
        "only the name the package lacks is unknown, got {messages:?}"
    );
    assert!(messages[0].contains("widgets::missing"), "got {messages:?}");

    let found = definitions_at(&backend, &uri, &caller, "widgets::card").await;
    assert!(
        found.iter().any(
            |l| l.uri.as_str().ends_with("/resources/views/card.blade.php")
                && l.uri.as_str().contains("/packages/widgets/")
        ),
        "go-to-definition should reach the package's template, got {found:?}"
    );
}

/// The directory a provider registers is found however the call spells it:
/// wrapped in `realpath()`, through a path helper, with a `./` segment, with
/// whitespace around the arrow, or two calls on one line.  A
/// `loadViewsFrom()` on anything but the provider itself registers nothing.
#[tokio::test]
async fn a_package_namespace_is_registered_however_its_directory_is_spelled() {
    let provider = "\
<?php
namespace Acme\\Widgets;

class WidgetsServiceProvider
{
    public function boot(): void
    {
        $this->loadViewsFrom(realpath(__DIR__ . '/../resources/admin'), 'wrapped');
        $this->loadViewsFrom(resource_path('views/vendor/shop'), 'helper');
        $this->loadViewsFrom(__DIR__ . '/./views', 'dotted');
        $this ->loadViewsFrom(__DIR__ . '/../resources/before', 'before');
        $this
            -> loadViewsFrom(__DIR__ . '/../resources/after', 'after');
        $this->loadViewsFrom(__DIR__ . '/a', 'one'); $this->loadViewsFrom(__DIR__ . '/b', 'two');
        static::loadViewsFrom(__DIR__ . '/../resources/admin', 'nope');
        $this->app->loadViewsFrom(__DIR__ . '/../resources/admin', 'alsonope');
    }
}
";
    let registered = [
        "wrapped", "helper", "dotted", "before", "after", "one", "two",
    ];
    let mut body: String = registered
        .iter()
        .map(|ns| format!("view('{ns}::card');\n        "))
        .collect();
    body.push_str("view('nope::card');\n        return view('alsonope::card');");
    let caller = controller("WidgetController", &body);
    let card = "<div class=\"card\"></div>\n";
    let (backend, _dir) = create_psr4_workspace(
        PACKAGE_COMPOSER,
        &[
            ("bootstrap/providers.php", PACKAGE_PROVIDER_LIST),
            ("packages/widgets/src/WidgetsServiceProvider.php", provider),
            ("packages/widgets/resources/admin/card.blade.php", card),
            ("resources/views/vendor/shop/card.blade.php", card),
            ("packages/widgets/src/views/card.blade.php", card),
            ("packages/widgets/resources/before/card.blade.php", card),
            ("packages/widgets/resources/after/card.blade.php", card),
            ("packages/widgets/src/a/card.blade.php", card),
            ("packages/widgets/src/b/card.blade.php", card),
            ("app/WidgetController.php", &caller),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/WidgetController.php").await;

    assert_eq!(
        view_diagnostics(&backend, &uri, &caller),
        vec![
            "Unknown view 'nope::card'".to_string(),
            "Unknown view 'alsonope::card'".to_string(),
        ]
    );
}

/// A package opened on its own has no application listing its providers.
/// The ones its `composer.json` declares for auto-discovery and the ones
/// its `testbench.yaml` lists are registered, so the view namespaces they
/// load resolve.  A provider neither names registers nothing.
#[tokio::test]
async fn a_package_project_registers_its_own_and_its_testbench_providers() {
    let composer = r#"{
    "name": "acme/widgets",
    "require": { "illuminate/support": "^11.0" },
    "require-dev": { "orchestra/testbench": "^9.0" },
    "autoload": { "psr-4": { "Acme\\Widgets\\": "src/" } },
    "autoload-dev": { "psr-4": { "Acme\\Widgets\\Tests\\": "tests/" } },
    "extra": { "laravel": { "providers": ["Acme\\Widgets\\WidgetsServiceProvider"] } }
}"#;
    let provider = |namespace: &str, class: &str, dir: &str, views: &str| {
        format!(
            "<?php\nnamespace {namespace};\n\nclass {class}\n{{\n    public function boot(): void\n    {{\n        $this->loadViewsFrom(__DIR__ . '{dir}', '{views}');\n    }}\n}}\n"
        )
    };
    let shipped = provider(
        "Acme\\Widgets",
        "WidgetsServiceProvider",
        "/../resources/views",
        "widgets",
    );
    let listed = provider(
        "Acme\\Widgets\\Tests",
        "TestServiceProvider",
        "/views",
        "fixtures",
    );
    let unlisted = provider(
        "Acme\\Widgets\\Tests",
        "UnlistedServiceProvider",
        "/views",
        "unlisted",
    );
    let caller = "\
<?php
namespace Acme\\Widgets;

class Renderer
{
    public function render(): mixed
    {
        view('widgets::card');
        view('fixtures::hello');
        view('fixtures::nested.inner');
        view('fixtures::missing');
        return view('unlisted::hello');
    }
}
";
    let (backend, _dir) = create_psr4_workspace(
        composer,
        &[
            (
                "testbench.yaml",
                "providers:\n  - Acme\\Widgets\\Tests\\TestServiceProvider\n",
            ),
            ("src/WidgetsServiceProvider.php", &shipped),
            ("tests/TestServiceProvider.php", &listed),
            ("tests/UnlistedServiceProvider.php", &unlisted),
            ("resources/views/card.blade.php", "<div></div>\n"),
            ("tests/views/hello.blade.php", "<p></p>\n"),
            ("tests/views/nested/inner.blade.php", "<p></p>\n"),
            ("src/Renderer.php", caller),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "src/Renderer.php").await;

    assert_eq!(
        view_diagnostics(&backend, &uri, caller),
        vec![
            "Unknown view 'fixtures::missing'".to_string(),
            "Unknown view 'unlisted::hello'".to_string(),
        ]
    );
}

/// `loadViewsFrom()` registers `resources/views/vendor/<namespace>` ahead
/// of the package's own directory, so a published copy is the template
/// Laravel renders.
#[tokio::test]
async fn a_published_copy_of_a_package_view_wins_over_the_original() {
    let caller = controller("WidgetController", "return view('widgets::card');");
    let (backend, _dir) = create_psr4_workspace(
        PACKAGE_COMPOSER,
        &[
            ("bootstrap/providers.php", PACKAGE_PROVIDER_LIST),
            (
                "packages/widgets/src/WidgetsServiceProvider.php",
                PACKAGE_VIEW_PROVIDER,
            ),
            (
                "packages/widgets/resources/views/card.blade.php",
                "<div class=\"card\"></div>\n",
            ),
            (
                "resources/views/vendor/widgets/card.blade.php",
                "<div class=\"card card--custom\"></div>\n",
            ),
            ("app/WidgetController.php", &caller),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/WidgetController.php").await;

    let found = definitions_at(&backend, &uri, &caller, "widgets::card").await;
    let first = found.first().expect("the view should resolve");
    assert!(
        first
            .uri
            .as_str()
            .ends_with("/resources/views/vendor/widgets/card.blade.php"),
        "the published copy is what renders, so it should be the first target, got {found:?}"
    );
}

/// A template that exists only in the published directory is still a
/// `package::name` view: the finder looks there before the package.
#[tokio::test]
async fn a_view_only_the_published_directory_holds_is_known() {
    let caller = controller("WidgetController", "return view('widgets::banner');");
    let (backend, _dir) = create_psr4_workspace(
        PACKAGE_COMPOSER,
        &[
            ("bootstrap/providers.php", PACKAGE_PROVIDER_LIST),
            (
                "packages/widgets/src/WidgetsServiceProvider.php",
                PACKAGE_VIEW_PROVIDER,
            ),
            (
                "packages/widgets/resources/views/card.blade.php",
                "<div class=\"card\"></div>\n",
            ),
            (
                "resources/views/vendor/widgets/banner.blade.php",
                "<div class=\"banner\"></div>\n",
            ),
            ("app/WidgetController.php", &caller),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/WidgetController.php").await;

    let messages = view_diagnostics(&backend, &uri, &caller);
    assert!(
        messages.is_empty(),
        "widgets::banner resolves through the published directory, got {messages:?}"
    );
}

// ─── Livewire 4's view locations ────────────────────────────────────────────

/// An application with Livewire installed as a path package, whose service
/// provider merges the package's own `config/livewire.php` the way the real
/// one does.
const LIVEWIRE_COMPOSER: &str = r#"{
    "require": { "laravel/framework": "^11.0" },
    "autoload": { "psr-4": { "App\\": "app/", "Livewire\\": "packages/livewire/src/" } }
}"#;

const LIVEWIRE_PROVIDER_LIST: &str =
    "<?php\nreturn [\n    Livewire\\LivewireServiceProvider::class,\n];\n";

const LIVEWIRE_PROVIDER: &str = "\
<?php
namespace Livewire;

class LivewireServiceProvider
{
    public function register(): void
    {
        $config = __DIR__.'/../config/livewire.php';
        $this->mergeConfigFrom($config, 'livewire');
    }
}
";

/// Livewire 4's shipped defaults.
const LIVEWIRE_4_CONFIG: &str = "\
<?php
return [
    'component_locations' => [
        resource_path('views/components'),
        resource_path('views/livewire'),
    ],
    'component_namespaces' => [
        'layouts' => resource_path('views/layouts'),
        'pages' => resource_path('views/pages'),
    ],
];
";

/// A Livewire 4 project with `package_config` as Livewire's own config,
/// `extra` on top, and a controller rendering each of `views`.  Returns the
/// `invalid_laravel_view` messages on the controller.
async fn livewire_view_diagnostics(
    package_config: &str,
    extra: &[(&str, &str)],
    views: &[&str],
) -> (
    phpantom_lsp::Backend,
    tempfile::TempDir,
    Uri,
    String,
    Vec<String>,
) {
    let body = views
        .iter()
        .map(|view| format!("view('{view}');"))
        .collect::<Vec<_>>()
        .join("\n        ");
    let caller = controller("PageController", &format!("{body}\n        return null;"));
    let mut files: Vec<(&str, &str)> = vec![
        ("bootstrap/providers.php", LIVEWIRE_PROVIDER_LIST),
        (
            "packages/livewire/src/LivewireServiceProvider.php",
            LIVEWIRE_PROVIDER,
        ),
        ("packages/livewire/config/livewire.php", package_config),
        ("resources/views/livewire/greeting.blade.php", "<p>Hi</p>\n"),
        ("resources/views/pages/dashboard.blade.php", "<p>Hi</p>\n"),
        ("app/PageController.php", &caller),
    ];
    files.extend_from_slice(extra);
    let (backend, dir) = create_psr4_workspace(LIVEWIRE_COMPOSER, &files);
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/PageController.php").await;
    let messages = view_diagnostics(&backend, &uri, &caller);
    (backend, dir, uri, caller, messages)
}

/// Livewire 4 makes each component location a view root and each component
/// namespace a view namespace, so a template there is a view by its name
/// relative to that directory.
#[tokio::test]
async fn a_livewire_4_location_is_a_view_root() {
    let (backend, _dir, uri, caller, messages) = livewire_view_diagnostics(
        LIVEWIRE_4_CONFIG,
        &[],
        &[
            "greeting",
            "livewire.greeting",
            "pages::dashboard",
            "greting",
        ],
    )
    .await;
    assert_eq!(messages.len(), 1, "only the misspelt name: {messages:?}");
    assert!(messages[0].contains("greting"), "got {messages:?}");

    let found = definitions_at(&backend, &uri, &caller, "pages::dashboard").await;
    assert!(
        found.iter().any(|l| l
            .uri
            .as_str()
            .ends_with("/resources/views/pages/dashboard.blade.php")),
        "go-to-definition should reach the namespaced template, got {found:?}"
    );
}

/// The project's own `config/livewire.php` replaces a setting the package
/// ships, while one it leaves out keeps the package's.
#[tokio::test]
async fn the_projects_livewire_config_replaces_the_package_locations() {
    let (_backend, _dir, _uri, _caller, messages) = livewire_view_diagnostics(
        LIVEWIRE_4_CONFIG,
        &[
            (
                "config/livewire.php",
                "<?php\nreturn [\n    'component_locations' => [resource_path('views/sfc')],\n];\n",
            ),
            ("resources/views/sfc/widget.blade.php", "<p>Hi</p>\n"),
        ],
        &["widget", "pages::dashboard", "greeting"],
    )
    .await;
    assert_eq!(messages.len(), 1, "only the dropped location: {messages:?}");
    assert!(messages[0].contains("'greeting'"), "got {messages:?}");
}

/// A location this cannot read could hold any view.
#[tokio::test]
async fn an_unreadable_livewire_location_judges_no_view() {
    let (_backend, _dir, _uri, _caller, messages) = livewire_view_diagnostics(
        LIVEWIRE_4_CONFIG,
        &[(
            "config/livewire.php",
            "<?php\nreturn [\n    'component_locations' => [$elsewhere],\n];\n",
        )],
        &["greting"],
    )
    .await;
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Livewire 3 has no component locations, so its directory is not a view
/// root.
#[tokio::test]
async fn livewire_3_adds_no_view_root() {
    let (_backend, _dir, _uri, _caller, messages) = livewire_view_diagnostics(
        "<?php\nreturn [\n    'class_namespace' => 'App\\\\Livewire',\n];\n",
        &[],
        &["livewire.greeting", "greeting"],
    )
    .await;
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("'greeting'"), "got {messages:?}");
}

// ─── Creating a missing view ────────────────────────────────────────────────

/// The file a "Create missing view" action on `line` of `content` would
/// create.
fn created_view_path(
    backend: &phpantom_lsp::Backend,
    uri: &Uri,
    content: &str,
    line: u32,
) -> std::path::PathBuf {
    let actions = get_code_actions_in_range(
        backend,
        uri.as_str(),
        content,
        Range::new(Position::new(line, 0), Position::new(line, 200)),
    );
    let action = find_action(&actions, "Create missing view").expect("should offer the action");
    let edit = action.edit.as_ref().expect("action should carry an edit");
    let Some(ops) = edit.document_changes.as_ref() else {
        panic!("expected resource operations, got {edit:?}");
    };
    match &ops[0] {
        DocumentChange::CreateFile(create) => create.uri.to_file_path().unwrap(),
        other => panic!("expected a CreateFile operation, got {other:?}"),
    }
}

/// Laravel treats `/` like `.` and ignores a leading separator, so a
/// slash-spelled missing view is created where the dotted name points.
#[test]
fn a_slash_spelled_missing_view_is_created_under_its_directories() {
    let caller = controller("ReportController", "return view('/reports/monthly');");
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/ReportController.php", &caller),
            ("resources/views/welcome.blade.php", "<p>hi</p>\n"),
        ],
    );
    let uri = Uri::from_file_path(dir.path().join("app/ReportController.php")).unwrap();
    backend.update_ast(uri.as_str(), &caller);

    let path = created_view_path(&backend, &uri, &caller, 4);
    assert_eq!(
        path,
        dir.path().join("resources/views/reports/monthly.blade.php")
    );
}

/// A missing `package::name` view belongs in the directory its package
/// registered, not in the application's view root.
#[tokio::test]
async fn a_missing_package_view_is_created_in_the_packages_directory() {
    let caller = controller("WidgetController", "return view('widgets::badge');");
    let (backend, _dir) = create_psr4_workspace(
        PACKAGE_COMPOSER,
        &[
            ("bootstrap/providers.php", PACKAGE_PROVIDER_LIST),
            (
                "packages/widgets/src/WidgetsServiceProvider.php",
                PACKAGE_VIEW_PROVIDER,
            ),
            (
                "packages/widgets/resources/views/card.blade.php",
                "<div class=\"card\"></div>\n",
            ),
            ("app/WidgetController.php", &caller),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/WidgetController.php").await;

    let path = created_view_path(&backend, &uri, &caller, 4);
    assert!(
        path.ends_with("packages/widgets/resources/views/badge.blade.php"),
        "the template should be created in the package's view directory, got {}",
        path.display()
    );
}

// ─── Data a call site passes ────────────────────────────────────────────────

/// `->with([...])` merges a whole array into the view's data, the same as
/// the data argument does.
#[tokio::test]
async fn an_array_passed_to_with_types_the_template_variables() {
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Item.php", ITEM_CLASS),
            (
                "app/ShopController.php",
                &controller(
                    "ShopController",
                    "return view('shop')->with(['item' => new Item()]);",
                ),
            ),
            ("resources/views/shop.blade.php", "{{ $item->name }}\n"),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ShopController.php"],
        "resources/views/shop.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(hover.contains("Item"), "got {hover}");
}

/// `compact()` reads the named locals, a typed parameter included.
#[tokio::test]
async fn compact_of_a_typed_parameter_types_the_template_variable() {
    let caller = "<?php\nnamespace App;\nclass ShopController {\n    public function show(Item $item): mixed {\n        return view('shop', compact('item'));\n    }\n}\n";
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Item.php", ITEM_CLASS),
            ("app/ShopController.php", caller),
            ("resources/views/shop.blade.php", "{{ $item->name }}\n"),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ShopController.php"],
        "resources/views/shop.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(hover.contains("Item"), "got {hover}");
}

/// A value whose type cannot be worked out still puts its name in scope:
/// the template receives it, whatever it is.
#[tokio::test]
async fn a_passed_variable_of_unknown_type_is_still_defined() {
    let caller = "<?php\nnamespace App;\nclass ShopController {\n    public function show($mystery): mixed {\n        return view('shop', ['thing' => $mystery]);\n    }\n}\n";
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/ShopController.php", caller),
            (
                "resources/views/shop.blade.php",
                "{{ $thing }}\n{{ $other }}\n",
            ),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ShopController.php"],
        "resources/views/shop.blade.php",
    )
    .await;

    let undefined = blade_undefined_variables(&backend, &blade);
    assert!(
        !undefined.iter().any(|m| m.contains("$thing")),
        "$thing is passed, so it is defined: {undefined:?}"
    );
    assert!(
        undefined.iter().any(|m| m.contains("$other")),
        "a variable nobody passes is still undefined: {undefined:?}"
    );
}

/// Two methods of one controller rendering the same view are two call
/// sites, and the template sees what either of them passes.
#[tokio::test]
async fn two_call_sites_in_one_file_union_their_types() {
    let caller = "<?php\nnamespace App;\nclass ShopController {\n    public function item(): mixed {\n        return view('shop', ['subject' => new Item()]);\n    }\n    public function coupon(): mixed {\n        return view('shop', ['subject' => new Coupon()]);\n    }\n}\n";
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Item.php", ITEM_CLASS),
            ("app/Coupon.php", COUPON_CLASS),
            ("app/ShopController.php", caller),
            ("resources/views/shop.blade.php", "{{ $subject }}\n"),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ShopController.php"],
        "resources/views/shop.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(
        hover.contains("Item") && hover.contains("Coupon"),
        "both call sites should contribute, got {hover}"
    );
}

/// A key written twice in one array literal keeps the last value, as PHP
/// does.
#[tokio::test]
async fn a_duplicate_key_in_the_data_array_keeps_the_last_value() {
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Item.php", ITEM_CLASS),
            ("app/Coupon.php", COUPON_CLASS),
            (
                "app/ShopController.php",
                &controller(
                    "ShopController",
                    "return view('shop', ['subject' => new Item(), 'subject' => new Coupon()]);",
                ),
            ),
            ("resources/views/shop.blade.php", "{{ $subject }}\n"),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ShopController.php"],
        "resources/views/shop.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(
        hover.contains("Coupon") && !hover.contains("Item"),
        "the later entry replaces the earlier one, got {hover}"
    );
}

/// `View::with()` assigns into the data the view was made with, so a key it
/// names replaces the one the data argument passed.
#[tokio::test]
async fn a_with_call_replaces_the_same_key_from_the_data_argument() {
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Item.php", ITEM_CLASS),
            ("app/Coupon.php", COUPON_CLASS),
            (
                "app/ShopController.php",
                &controller(
                    "ShopController",
                    "return view('shop', ['subject' => new Item()])->with('subject', new Coupon());",
                ),
            ),
            ("resources/views/shop.blade.php", "{{ $subject }}\n"),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ShopController.php"],
        "resources/views/shop.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(
        hover.contains("Coupon") && !hover.contains("Item"),
        "->with() overwrites the data argument's entry, got {hover}"
    );
}

// ─── Which template a call site feeds ───────────────────────────────────────

/// A dotted name reaches the template in the matching subdirectory.
#[tokio::test]
async fn a_nested_view_name_types_the_template_in_its_subdirectory() {
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Item.php", ITEM_CLASS),
            (
                "app/ShopController.php",
                &controller(
                    "ShopController",
                    "return view('shop.items.show', ['item' => new Item()]);",
                ),
            ),
            (
                "resources/views/shop/items/show.blade.php",
                "{{ $item->name }}\n",
            ),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ShopController.php"],
        "resources/views/shop/items/show.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(hover.contains("Item"), "got {hover}");
}

/// A slash-spelled name is the same view as the dotted one, so its data
/// reaches the same template.
#[tokio::test]
async fn a_slash_spelled_view_name_types_the_same_template() {
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Item.php", ITEM_CLASS),
            (
                "app/ShopController.php",
                &controller(
                    "ShopController",
                    "return view('shop/items/show', ['item' => new Item()]);",
                ),
            ),
            (
                "resources/views/shop/items/show.blade.php",
                "{{ $item->name }}\n",
            ),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ShopController.php"],
        "resources/views/shop/items/show.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(hover.contains("Item"), "got {hover}");
}

/// A template under a root `config/view.php` adds is addressed by the same
/// bare name, and receives that name's data.
#[tokio::test]
async fn a_template_under_a_configured_view_root_is_typed_by_its_call_site() {
    let view_config = "<?php\nreturn [\n    'paths' => [\n        base_path('resources/backoffice/views'),\n        resource_path('views'),\n    ],\n];\n";
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("config/view.php", view_config),
            ("app/Item.php", ITEM_CLASS),
            (
                "app/PanelController.php",
                &controller(
                    "PanelController",
                    "return view('panel', ['item' => new Item()]);",
                ),
            ),
            (
                "resources/backoffice/views/panel.blade.php",
                "{{ $item->name }}\n",
            ),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/PanelController.php"],
        "resources/backoffice/views/panel.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(hover.contains("Item"), "got {hover}");
}

/// A package's own template is fed by the `package::name` calls that
/// render it.
#[tokio::test]
async fn a_package_template_is_typed_by_its_namespaced_call_site() {
    let (backend, _dir) = create_psr4_workspace(
        PACKAGE_COMPOSER,
        &[
            ("bootstrap/providers.php", PACKAGE_PROVIDER_LIST),
            (
                "packages/widgets/src/WidgetsServiceProvider.php",
                PACKAGE_VIEW_PROVIDER,
            ),
            ("app/Item.php", ITEM_CLASS),
            (
                "app/WidgetController.php",
                &controller(
                    "WidgetController",
                    "return view('widgets::card', ['item' => new Item()]);",
                ),
            ),
            (
                "packages/widgets/resources/views/card.blade.php",
                "{{ $item->name }}\n",
            ),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let blade = open_callers_then_template(
        &backend,
        &["app/WidgetController.php"],
        "packages/widgets/resources/views/card.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(hover.contains("Item"), "got {hover}");
}

/// The published copy of a package template is what a `package::name` call
/// renders, so that call's data types it.
#[tokio::test]
async fn a_published_package_template_is_typed_by_its_namespaced_call_site() {
    let (backend, _dir) = create_psr4_workspace(
        PACKAGE_COMPOSER,
        &[
            ("bootstrap/providers.php", PACKAGE_PROVIDER_LIST),
            (
                "packages/widgets/src/WidgetsServiceProvider.php",
                PACKAGE_VIEW_PROVIDER,
            ),
            ("app/Item.php", ITEM_CLASS),
            (
                "app/WidgetController.php",
                &controller(
                    "WidgetController",
                    "return view('widgets::card', ['item' => new Item()]);",
                ),
            ),
            (
                "packages/widgets/resources/views/card.blade.php",
                "<div class=\"card\"></div>\n",
            ),
            (
                "resources/views/vendor/widgets/card.blade.php",
                "{{ $item->name }}\n",
            ),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let blade = open_callers_then_template(
        &backend,
        &["app/WidgetController.php"],
        "resources/views/vendor/widgets/card.blade.php",
    )
    .await;

    let hover = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(hover.contains("Item"), "got {hover}");
}

// ─── Keeping up with edits ──────────────────────────────────────────────────

/// Replace a caller's text on disk and in the editor, the way saving an
/// edit does.
async fn rewrite_caller(backend: &phpantom_lsp::Backend, relative: &str, content: &str) {
    std::fs::write(workspace_path(backend, relative), content).unwrap();
    open_php_file(backend, relative).await;
}

/// What a caller passed before an edit is gone after it: the template
/// follows the call site's current data, not the first one it saw.
#[tokio::test]
async fn editing_the_call_site_retypes_the_template() {
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Item.php", ITEM_CLASS),
            ("app/Coupon.php", COUPON_CLASS),
            (
                "app/ShopController.php",
                &controller(
                    "ShopController",
                    "return view('shop', ['subject' => new Item()]);",
                ),
            ),
            ("resources/views/shop.blade.php", "{{ $subject }}\n"),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ShopController.php"],
        "resources/views/shop.blade.php",
    )
    .await;
    let before = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(before.contains("Item"), "got {before}");

    rewrite_caller(
        &backend,
        "app/ShopController.php",
        &controller(
            "ShopController",
            "return view('shop', ['subject' => new Coupon()]);",
        ),
    )
    .await;
    open_blade_template(&backend, "resources/views/shop.blade.php").await;

    let after = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(
        after.contains("Coupon") && !after.contains("Item"),
        "the edited call site's type should replace the old one, got {after}"
    );
}

/// One caller that stops rendering a template takes only its own data
/// with it; another caller's contribution stays.
#[tokio::test]
async fn a_caller_that_stops_rendering_leaves_the_other_callers_data() {
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Item.php", ITEM_CLASS),
            ("app/Coupon.php", COUPON_CLASS),
            (
                "app/ItemController.php",
                &controller(
                    "ItemController",
                    "return view('shop', ['subject' => new Item()]);",
                ),
            ),
            (
                "app/CouponController.php",
                &controller(
                    "CouponController",
                    "return view('shop', ['subject' => new Coupon()]);",
                ),
            ),
            ("resources/views/shop.blade.php", "{{ $subject }}\n"),
            ("resources/views/elsewhere.blade.php", "\n"),
        ],
    );
    let blade = open_callers_then_template(
        &backend,
        &["app/ItemController.php", "app/CouponController.php"],
        "resources/views/shop.blade.php",
    )
    .await;
    let before = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(
        before.contains("Item") && before.contains("Coupon"),
        "got {before}"
    );

    rewrite_caller(
        &backend,
        "app/ItemController.php",
        &controller(
            "ItemController",
            "return view('elsewhere', ['subject' => new Item()]);",
        ),
    )
    .await;
    open_blade_template(&backend, "resources/views/shop.blade.php").await;

    let after = markup_hover_at(&backend, &blade, 0, 4).await;
    assert!(
        after.contains("Coupon") && !after.contains("Item"),
        "only the caller that moved away should drop out, got {after}"
    );
}

// ─── Find All References ────────────────────────────────────────────────────

/// The references reported a couple of characters into the first
/// occurrence of `needle` in `content`, as `(file name, line)` pairs.
async fn view_references_at(
    backend: &phpantom_lsp::Backend,
    uri: &Uri,
    content: &str,
    needle: &str,
    include_declaration: bool,
) -> Vec<(String, u32)> {
    let position = position_of(content, needle);
    let found = find_references(
        backend,
        uri,
        Position::new(position.line, position.character + 2),
        include_declaration,
    )
    .await;
    let mut sites: Vec<(String, u32)> = found
        .iter()
        .map(|l| {
            let path = l.uri.path();
            let name = path.rsplit('/').next().unwrap_or(path).to_string();
            (name, l.range.start.line)
        })
        .collect();
    sites.sort();
    sites
}

const PROFILE_PAGE: &str = "\
<div>
    @include('users.profile')
    @each('users.profile', $users, 'user')
</div>
";

/// A workspace with two controllers that render `users.profile`, a page
/// that includes it, and the template itself, scanned.
async fn profile_workspace() -> (phpantom_lsp::Backend, tempfile::TempDir, String) {
    let caller = controller("UserController", "return view('users.profile');");
    let other = controller(
        "TeamController",
        "return view('users.profile', ['user' => 1]);",
    );
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/UserController.php", &caller),
            ("app/TeamController.php", &other),
            ("resources/views/page.blade.php", PROFILE_PAGE),
            (
                "resources/views/users/profile.blade.php",
                "<p>{{ $user }}</p>\n",
            ),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    (backend, dir, caller)
}

/// Every PHP call site that names a view is a reference to it.
///
/// Case adapted from laravel-lsp's MIT-licensed test suite.
#[tokio::test]
async fn find_references_on_a_view_name_reaches_every_php_caller() {
    let (backend, _dir, caller) = profile_workspace().await;
    let uri = open_php_file(&backend, "app/UserController.php").await;

    let found = view_references_at(&backend, &uri, &caller, "users.profile", false).await;
    assert_eq!(
        found
            .iter()
            .filter(|(file, _)| file.ends_with("Controller.php"))
            .cloned()
            .collect::<Vec<_>>(),
        vec![
            ("TeamController.php".to_string(), 4),
            ("UserController.php".to_string(), 4),
        ]
    );
}

/// With the declaration included, the template the name resolves to is one
/// of the references, as go-to-definition already finds it.
#[tokio::test]
async fn find_references_on_a_view_name_includes_the_template_as_its_declaration() {
    let (backend, _dir, caller) = profile_workspace().await;
    let uri = open_php_file(&backend, "app/UserController.php").await;
    let found = view_references_at(&backend, &uri, &caller, "users.profile", true).await;
    assert!(
        found.contains(&("profile.blade.php".to_string(), 0)),
        "{found:?}"
    );
}

/// `@include` and `@each` name a view as surely as `view()` does.
#[tokio::test]
async fn find_references_on_a_view_name_reaches_blade_includes() {
    let (backend, _dir, caller) = profile_workspace().await;
    let uri = open_php_file(&backend, "app/UserController.php").await;
    let expected = vec![
        ("TeamController.php".to_string(), 4),
        ("UserController.php".to_string(), 4),
        ("page.blade.php".to_string(), 1),
        ("page.blade.php".to_string(), 2),
    ];
    assert_eq!(
        view_references_at(&backend, &uri, &caller, "users.profile", false).await,
        expected
    );

    let page = open_blade_template(&backend, "resources/views/page.blade.php").await;
    assert_eq!(
        view_references_at(&backend, &page, PROFILE_PAGE, "users.profile", false).await,
        expected
    );
}

// ─── view-string ────────────────────────────────────────────────────────────

/// A class whose `render()` takes a `view-string`, plus callers passing it
/// a name the project ships, one it does not, and a runtime value.
const VIEW_STRING_RENDERER: &str = r#"<?php
namespace App;

class Renderer
{
    /**
     * @param view-string $view
     */
    public function render(string $view): mixed
    {
        return view($view);
    }

    public function callers(string $dynamic): void
    {
        $this->render('users.profile');
        $this->render('users.nope');
        $this->render($dynamic);
        $this->render('users' . '.profile');
    }
}
"#;

/// A `view-string` parameter is checked against the templates the project
/// actually ships, the same set `view('…')` is checked against, and reports
/// the name rather than the type. Anything but a literal is left alone: a
/// variable may well hold a real view name at runtime.
#[tokio::test]
async fn a_view_string_parameter_reports_a_name_no_template_answers() {
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Renderer.php", VIEW_STRING_RENDERER),
            (
                "resources/views/users/profile.blade.php",
                "<p>profile</p>\n",
            ),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/Renderer.php").await;

    assert_eq!(
        view_diagnostics(&backend, &uri, VIEW_STRING_RENDERER),
        vec!["Unknown view 'users.nope'".to_string()],
    );
}

/// The parameter is still a `string`, so nothing about passing one is a
/// type error — neither the misspelled literal, which is reported as an
/// unknown view instead, nor a plain `string` variable.
#[tokio::test]
async fn a_view_string_parameter_is_still_a_string() {
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Renderer.php", VIEW_STRING_RENDERER),
            (
                "resources/views/users/profile.blade.php",
                "<p>profile</p>\n",
            ),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/Renderer.php").await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), VIEW_STRING_RENDERER, &mut diags);
    assert!(
        messages_with_code(&diags, "type_mismatch_argument").is_empty(),
        "a view-string parameter accepts every string: {:?}",
        messages_with_code(&diags, "type_mismatch_argument"),
    );
    // `view($view)` inside `render()` passes the parameter straight on, so
    // the docblock type has to read as a string there too.
    assert!(
        messages_with_code(&diags, "type_mismatch_return").is_empty(),
        "{:?}",
        messages_with_code(&diags, "type_mismatch_return"),
    );
}

/// A name in a package namespace no provider registered is unjudgeable —
/// the package's own templates are not enumerable — while one in a
/// namespace that *is* registered is checked like any other.
#[tokio::test]
async fn a_view_string_naming_an_unregistered_package_is_left_alone() {
    let caller = r#"<?php
namespace App;

class PackageRenderer
{
    /** @param view-string $view */
    public function render(string $view): void {}

    public function callers(): void
    {
        $this->render('widgets::card');
        $this->render('widgets::missing');
        $this->render('unregistered::anything');
    }
}
"#;
    let (backend, _dir) = create_psr4_workspace(
        PACKAGE_COMPOSER,
        &[
            ("bootstrap/providers.php", PACKAGE_PROVIDER_LIST),
            (
                "packages/widgets/src/WidgetsServiceProvider.php",
                PACKAGE_VIEW_PROVIDER,
            ),
            (
                "packages/widgets/resources/views/card.blade.php",
                "<div class=\"card\"></div>\n",
            ),
            ("app/PackageRenderer.php", caller),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/PackageRenderer.php").await;

    assert_eq!(
        view_diagnostics(&backend, &uri, caller),
        vec!["Unknown view 'widgets::missing'".to_string()],
    );
}

/// A project the view scan found no templates in says nothing about any
/// name, so a `view-string` argument there is left alone rather than
/// reported wholesale.
#[tokio::test]
async fn a_view_string_is_left_alone_when_the_project_ships_no_views() {
    let caller = r#"<?php
namespace App;

class Renderer
{
    /** @param view-string $view */
    public function render(string $view): void {}

    public function callers(): void
    {
        $this->render('anything.at.all');
    }
}
"#;
    let (backend, _dir) =
        create_psr4_workspace(LARAVEL_APP_COMPOSER, &[("app/Renderer.php", caller)]);
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/Renderer.php").await;

    assert!(view_diagnostics(&backend, &uri, caller).is_empty());
}

/// Typing inside a `view-string` argument offers the project's templates,
/// filtered by what is typed so far, and each item replaces the whole
/// literal so a dotted name survives the editor's word-based filtering.
#[tokio::test]
async fn a_view_string_argument_completes_the_projects_templates() {
    let caller = r#"<?php
namespace App;

class Renderer
{
    /** @param view-string $view */
    public function render(string $view): void {}

    /** Not a template name, so no templates are offered for it. */
    public function label(string $text): void {}

    public function callers(): void
    {
        $this->render('users.');
        $this->label('');
    }
}
"#;
    let (backend, _dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/Renderer.php", caller),
            ("resources/views/users/profile.blade.php", "<p>p</p>\n"),
            ("resources/views/users/settings.blade.php", "<p>s</p>\n"),
            ("resources/views/dashboard.blade.php", "<p>d</p>\n"),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/Renderer.php").await;

    let cursor = position_of(caller, "users.");
    let inside = Position {
        line: cursor.line,
        character: cursor.character + "users.".len() as u32,
    };
    let items =
        crate::common::complete_at(&backend, &uri, caller, inside.line, inside.character).await;
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, vec!["users.profile", "users.settings"]);
    // The edit replaces the typed prefix rather than appending to it.
    let Some(CompletionItemTextEdit::TextEdit(edit)) = &items[0].text_edit else {
        panic!("expected a text edit, got {:?}", items[0].text_edit);
    };
    assert_eq!(edit.new_text, "users.profile");
    assert_eq!(edit.range.end, inside);

    // A plain `string` parameter is not a template name.
    let label_cursor = position_of(caller, "$this->label('");
    let empty = Position {
        line: label_cursor.line,
        character: label_cursor.character + "$this->label('".len() as u32,
    };
    let offered =
        crate::common::complete_labels_at(&backend, &uri, caller, empty.line, empty.character)
            .await;
    assert!(
        !offered.iter().any(|label| label == "dashboard"),
        "a plain string parameter should not offer templates, got {offered:?}"
    );
}
