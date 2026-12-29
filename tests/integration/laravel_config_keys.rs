//! Tests for config-key completion and diagnostics.
//!
//! An application owns its whole configuration, so a key under a root no
//! config file declares is reported as readily as a typo inside one.  A
//! library package ships no `config/` directory of its own: its keys come
//! from the host application's config files, which we never see, so none of
//! them are judged.  Neither are keys under a namespace a service provider
//! registers from a file we cannot read.  `Config::set()` is a write: it
//! declares the key it names, so a later read of that key is as valid as a
//! read of one declared on disk.
use crate::common::message_text;

use crate::common::{
    LARAVEL_APP_COMPOSER, LARAVEL_SRC_COMPOSER, complete_at_opened,
    create_initialized_psr4_workspace, create_psr4_workspace, find_references, open_document,
    open_php, position_after, slow_diagnostic_messages,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// A package: the framework is a dev dependency of its test suite, and the
/// configuration it reads belongs to whatever application installs it.
const PACKAGE_COMPOSER_JSON: &str = r#"{
    "name": "acme/widgets",
    "require": { "illuminate/support": "^11.0" },
    "require-dev": { "laravel/framework": "^11.0" },
    "autoload": { "psr-4": { "App\\": "src/" } }
}"#;

const APP_CONFIG: &str = "\
<?php
return [
    'name' => 'Acme',
    'timezone' => 'UTC',
];
";

const FILESYSTEMS_CONFIG: &str = "\
<?php
return [
    'disks' => [
        'local' => ['driver' => 'local'],
    ],
];
";

const CONSUMER: &str = "\
<?php
namespace App;

use Illuminate\\Support\\Facades\\Config;

class Settings {
    public function demo(): void {
        config('app.name');
        config('acme.gateway.key');
        Config::set('filesystems.disks.ondemand', ['driver' => 'local']);
        config('app.tzimezone');
    }
}
";

/// The shapes that declare a key at runtime, each followed by a read of what
/// it declared.
const RUNTIME_WRITER: &str = "\
<?php
namespace App;

use Illuminate\\Support\\Facades\\Config;
use Illuminate\\Support\\Facades\\Storage;

class Fixtures {
    public function setUp(): void {
        Config::set('filesystems.disks.ondemand', ['driver' => 'local']);
        config(['filesystems.disks.inline' => ['driver' => 'local']]);
        Storage::fake('scratch');
    }

    public function demo(): void {
        Storage::disk('ondemand');
        config('filesystems.disks.inline.driver');
        Storage::disk('scratch');
        Storage::disk('nowhere');
    }
}
";

async fn config_diagnostics_for(
    composer_json: &str,
    consumer_path: &str,
    consumer: &str,
) -> Vec<String> {
    config_diagnostics_with(composer_json, consumer_path, consumer, &[]).await
}

async fn config_diagnostics_with(
    composer_json: &str,
    consumer_path: &str,
    consumer: &str,
    extra: &[(&str, &str)],
) -> Vec<String> {
    let mut files = vec![
        ("config/app.php", APP_CONFIG),
        ("config/filesystems.php", FILESYSTEMS_CONFIG),
        (consumer_path, consumer),
    ];
    files.extend_from_slice(extra);
    let (backend, dir) = create_psr4_workspace(composer_json, &files);
    backend.initialized(InitializedParams {}).await;

    let uri = Uri::from_file_path(dir.path().join(consumer_path)).unwrap();
    open_php(&backend, &uri, consumer).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), consumer, &mut diags);

    diags
        .iter()
        .filter(
            |d| matches!(&d.code, Some(Code::String(s)) if s == "invalid_laravel_config" || s == "invalid_laravel_storage_disk"),
        )
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

#[tokio::test]
async fn an_unknown_key_in_an_application_is_reported() {
    let messages = config_diagnostics_for(LARAVEL_SRC_COMPOSER, "src/Settings.php", CONSUMER).await;

    assert_eq!(
        messages,
        vec![
            "Unknown config key 'acme.gateway.key'".to_string(),
            "Unknown config key 'app.tzimezone'".to_string(),
        ],
        "a key under an undeclared root and a typo are both unknown, a written key is not"
    );
}

const PROVIDER_LIST: &str =
    "<?php\nreturn [\n    App\\Providers\\AcmeServiceProvider::class,\n];\n";

fn acme_provider(register: &str) -> String {
    format!(
        "<?php\nnamespace App\\Providers;\n\nclass AcmeServiceProvider\n{{\n    public function register(): void\n    {{\n        {register}\n    }}\n}}\n"
    )
}

/// A namespace a provider registers is real even when the file behind it is
/// missing, so its keys cannot be judged; the rest of the configuration
/// still can.
#[tokio::test]
async fn a_provider_namespace_whose_file_is_missing_is_unjudgeable() {
    let provider =
        acme_provider("$this->mergeConfigFrom(__DIR__.'/../../config-missing/acme.php', 'acme');");
    let messages = config_diagnostics_with(
        LARAVEL_SRC_COMPOSER,
        "src/Settings.php",
        CONSUMER,
        &[
            ("bootstrap/providers.php", PROVIDER_LIST),
            ("src/Providers/AcmeServiceProvider.php", &provider),
        ],
    )
    .await;

    assert_eq!(
        messages,
        vec!["Unknown config key 'app.tzimezone'".to_string()],
    );
}

/// A provider that names its config namespace at runtime may have registered
/// any root, so only keys under a root we read are judged.
#[tokio::test]
async fn a_provider_namespace_named_at_runtime_leaves_unknown_roots_alone() {
    let provider = acme_provider(
        "$this->mergeConfigFrom(__DIR__.'/../../config-missing/acme.php', $this->name);",
    );
    let messages = config_diagnostics_with(
        LARAVEL_SRC_COMPOSER,
        "src/Settings.php",
        CONSUMER,
        &[
            ("bootstrap/providers.php", PROVIDER_LIST),
            ("src/Providers/AcmeServiceProvider.php", &provider),
        ],
    )
    .await;

    assert_eq!(
        messages,
        vec!["Unknown config key 'app.tzimezone'".to_string()],
    );
}

#[tokio::test]
async fn a_key_written_at_runtime_is_a_declaration() {
    let messages =
        config_diagnostics_for(LARAVEL_SRC_COMPOSER, "src/Fixtures.php", RUNTIME_WRITER).await;

    assert_eq!(
        messages.len(),
        1,
        "only the disk nothing configures is unknown, got: {messages:?}"
    );
    assert!(
        messages[0].contains("storage disk 'nowhere'"),
        "the flagged key should be the unconfigured disk, got: {}",
        messages[0]
    );
}

/// `has()` asks whether a key exists, so a key it does not find is the
/// answer the call was written to get rather than a typo.
#[tokio::test]
async fn an_existence_check_does_not_report_its_key() {
    let consumer = "\
<?php
namespace App;

use Illuminate\\Support\\Facades\\Config;

class Flags {
    public function demo(): void {
        if (Config::has('app.feature')) {}
        if (config()->has('app.feature')) {}
        config('app.feature');
    }
}
";
    let messages = config_diagnostics_for(LARAVEL_SRC_COMPOSER, "src/Flags.php", consumer).await;

    assert_eq!(
        messages,
        vec!["Unknown config key 'app.feature'".to_string()],
        "only the read is reported, not the existence checks"
    );
}

/// The config repository taken out of the container reads and writes keys
/// like the one `config()` returns.
#[tokio::test]
async fn the_containers_config_repository_reads_and_writes_keys() {
    let (backend, _dir) =
        create_psr4_workspace(LARAVEL_APP_COMPOSER, &[("config/app.php", APP_CONFIG)]);
    backend.initialized(InitializedParams {}).await;

    let content = r#"<?php
class Settings
{
    public function apply($app): void
    {
        $this->app['config']->set('app.a', 1);
        $app->make('config')->set('app.b', 1);
        app('config')->set(['app.c' => 1]);
        resolve('config')->get('app.a');
        $app['config']->get('app.b');
        app('config')->get('app.c');
        $app['config']->get('app.missing');
        $app['cache']->get('app.not_config');
    }
}
"#;
    assert_eq!(
        slow_diagnostic_messages(
            &backend,
            "file:///settings.php",
            content,
            "invalid_laravel_config"
        ),
        ["Unknown config key 'app.missing'"],
    );
}

#[tokio::test]
async fn a_library_reads_config_its_host_application_declares() {
    let messages =
        config_diagnostics_for(PACKAGE_COMPOSER_JSON, "src/Settings.php", CONSUMER).await;

    assert!(
        messages.is_empty(),
        "a package's config comes from the application that installs it, got: {messages:?}"
    );
}

#[tokio::test]
async fn config_array_keys_complete_and_replace_the_typed_prefix() {
    let consumer = r#"<?php
namespace App;
use Illuminate\Support\Facades\Config;

Config::set(['app.na' => 'Acme']);
Config::set(array('app.na' => 'Acme'));
config(['app.na' => 'Acme']);
config(array('app.na' => 'Acme'));
Config::set(['app.name' => 'app.na']);
config(['app.name' => 'app.na']);
Config::set('app.name', ['app.na' => 'Acme']);
config('app.name', ['app.na' => 'Acme']);
"#;
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("config/app.php", APP_CONFIG),
            ("src/Settings.php", consumer),
        ],
        "src/Settings.php",
    )
    .await;

    for needle in [
        "Config::set(['app.na",
        "Config::set(array('app.na",
        "config(['app.na",
        "config(array('app.na",
    ] {
        let position = position_after(consumer, needle);
        let items = complete_at_opened(&backend, &uri, position.line, position.character).await;
        let prefix = &needle[needle.len() - 6..];
        assert!(items.iter().all(|item| item.label.starts_with(prefix)));
        let item = items
            .iter()
            .find(|item| item.label == "app.name")
            .unwrap_or_else(|| panic!("completion at `{needle}`: {items:?}"));
        assert_eq!(item.kind, Some(CompletionItemKind::Property));
        let Some(CompletionItemTextEdit::TextEdit(edit)) = &item.text_edit else {
            panic!("config key completion should replace the typed prefix");
        };
        assert_eq!(edit.new_text, "app.name");
        assert_eq!(
            edit.range,
            Range::new(
                Position::new(position.line, position.character - 6),
                position,
            ),
        );
    }

    for needle in [
        "Config::set(['app.name' => 'app.na",
        "config(['app.name' => 'app.na",
        "Config::set('app.name', ['app.na",
        "config('app.name', ['app.na",
    ] {
        let position = position_after(consumer, needle);
        let items = complete_at_opened(&backend, &uri, position.line, position.character).await;
        assert!(
            items.iter().all(|item| item.label != "app.name"),
            "config keys should not complete at `{needle}`, got {items:?}",
        );
    }
}

/// Every way of reading a key is checked: a named `key:` argument, a
/// nullsafe call on the repository, the global `Config` alias and a typed
/// getter.  A `default:` argument is a value, not a key, even when it comes
/// first.
#[tokio::test]
async fn every_read_shape_is_checked_and_defaults_are_left_alone() {
    let consumer = "\
<?php
namespace App;

use Illuminate\\Support\\Facades\\Config;

class Settings {
    public function demo(): void {
        config(key: 'app.nope_named');
        config()?->get('app.nope_nullsafe');
        \\Config::get('app.nope_alias');
        Config::boolean('app.nope_typed');
        config(default: 'app.not_a_key', key: 'app.name');
        Config::get('app.timezone', default: 'app.not_a_key_either');
    }
}
";
    let messages = config_diagnostics_for(LARAVEL_SRC_COMPOSER, "src/Settings.php", consumer).await;

    assert_eq!(
        messages,
        vec![
            "Unknown config key 'app.nope_named'".to_string(),
            "Unknown config key 'app.nope_nullsafe'".to_string(),
            "Unknown config key 'app.nope_alias'".to_string(),
            "Unknown config key 'app.nope_typed'".to_string(),
        ]
    );
}

/// A key with a variable in it names no one key, so it is not checked.  A
/// string that only looks interpolated (single quotes, an escaped `$`) is a
/// literal.  A heredoc or nowdoc is not read as a key, with or without a
/// variable in it.
#[tokio::test]
async fn interpolated_keys_are_left_alone_and_literal_spellings_are_checked() {
    let consumer = r#"<?php
namespace App;

class Settings {
    public function broker(): string { return 'x'; }

    public function demo(string $broker, array $config, Settings $model): void {
        config("app.$broker.table");
        config("app.{$broker}.table");
        config("app.{$this->broker()}.table");
        config("app.{$model->broker()}.table");
        config("app.$config[broker].table");
        config("app.$model->broker.table");
        config(<<<EOT
            app.$broker.table
            EOT);

        config("app.name");
        config(<<<'EOT'
            app.timezone
            EOT);
        config(<<<EOT
            app.name
            EOT);

        config('app.$broker.single');
        config("app.\$broker.escaped");
        config(<<<'EOT'
            app.nope_nowdoc
            EOT);
        config(<<<EOT
            app.nope_heredoc
            EOT);
    }
}
"#;
    let messages = config_diagnostics_for(LARAVEL_SRC_COMPOSER, "src/Settings.php", consumer).await;

    assert_eq!(
        messages,
        vec![
            "Unknown config key 'app.$broker.single'".to_string(),
            "Unknown config key 'app.$broker.escaped'".to_string(),
        ]
    );
}

/// A read inside a component tag is checked wherever the tag holds PHP: a
/// bound attribute of an `<x-…>` or `<flux:…>` tag, self-closing or not,
/// and an echo inside a plain attribute.
#[tokio::test]
async fn config_reads_in_component_attributes_are_checked() {
    let view = "\
<x-button :href=\"config('app.nope_self_closing')\" />
<x-button :href=\"config('app.nope_paired')\">Reports</x-button>
<flux:button :href=\"config('app.nope_flux', $report)\">Show</flux:button>
<x-input placeholder=\"{{ config('app.nope_echo') }}\" />
<x-input placeholder=\"{{ config('app.name') }}\" :value=\"config('app.timezone')\" />
";
    let view_path = "resources/views/welcome.blade.php";
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[("config/app.php", APP_CONFIG), (view_path, view)],
    );
    backend.initialized(InitializedParams {}).await;

    let view_uri = Uri::from_file_path(dir.path().join(view_path)).unwrap();
    open_document(&backend, &view_uri, "blade", view).await;
    let effective = backend
        .blade_virtual_php(view_uri.as_str())
        .unwrap_or_else(|| view.to_string());
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(view_uri.as_str(), &effective, &mut diags);
    let flagged: Vec<(String, u32)> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_config"))
        .map(|d| (message_text(&d.message).to_string(), d.range.start.line))
        .collect();
    assert_eq!(
        flagged,
        vec![
            ("Unknown config key 'app.nope_self_closing'".to_string(), 0),
            ("Unknown config key 'app.nope_paired'".to_string(), 1),
            ("Unknown config key 'app.nope_flux'".to_string(), 2),
            ("Unknown config key 'app.nope_echo'".to_string(), 3),
        ]
    );
}

/// Reads in Blade templates are checked like reads in PHP, and are among the
/// references to the key they name.
#[tokio::test]
async fn config_reads_in_blade_are_checked_and_referenced() {
    let view = "<h1>{{ config('app.name') }}</h1>\n<p>{{ config('app.nope') }}</p>\n";
    let view_path = "resources/views/welcome.blade.php";
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("config/app.php", APP_CONFIG),
            (
                "app/Settings.php",
                "<?php\nnamespace App;\nclass Settings {\n    public function name(): string { return config('app.name'); }\n}\n",
            ),
            (view_path, view),
        ],
    );
    backend.initialized(InitializedParams {}).await;

    let view_uri = Uri::from_file_path(dir.path().join(view_path)).unwrap();
    open_document(&backend, &view_uri, "blade", view).await;
    let effective = backend
        .blade_virtual_php(view_uri.as_str())
        .unwrap_or_else(|| view.to_string());
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(view_uri.as_str(), &effective, &mut diags);
    let flagged: Vec<(String, u32)> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_config"))
        .map(|d| (message_text(&d.message).to_string(), d.range.start.line))
        .collect();
    assert_eq!(
        flagged,
        vec![("Unknown config key 'app.nope'".to_string(), 1)]
    );

    let config_uri = Uri::from_file_path(dir.path().join("config/app.php")).unwrap();
    open_php(&backend, &config_uri, APP_CONFIG).await;
    let found = find_references(
        &backend,
        &config_uri,
        position_after(APP_CONFIG, "'n"),
        false,
    )
    .await;
    assert!(
        found
            .iter()
            .any(|location| location.uri == view_uri && location.range.start.line == 0),
        "the Blade read should be a reference: {found:?}"
    );
    assert!(
        found
            .iter()
            .any(|location| location.uri.as_str().ends_with("/app/Settings.php")),
        "the PHP read should be a reference: {found:?}"
    );
}

/// `config/database.php` is read for the schema as well, and declares keys
/// like any other config file.
#[tokio::test]
async fn a_key_added_on_disk_is_known_in_every_config_file() {
    let consumer = "<?php\nconfig('database.added');\nconfig('app.added');\n";
    let config = "<?php\nreturn ['name' => 1];\n";
    let (backend, dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("config/database.php", config),
            ("config/app.php", config),
            ("src/consumer.php", consumer),
        ],
        "src/consumer.php",
    )
    .await;
    let unknown =
        || slow_diagnostic_messages(&backend, uri.as_str(), consumer, "invalid_laravel_config");
    assert_eq!(
        unknown(),
        [
            "Unknown config key 'database.added'",
            "Unknown config key 'app.added'"
        ]
    );

    for (file, left) in [
        (
            "config/database.php",
            &["Unknown config key 'app.added'"][..],
        ),
        ("config/app.php", &[]),
    ] {
        let path = dir.path().join(file);
        std::fs::write(&path, "<?php\nreturn ['name' => 1, 'added' => 1];\n").unwrap();
        backend
            .did_change_watched_files(DidChangeWatchedFilesParams {
                changes: vec![FileEvent {
                    uri: Uri::from_file_path(&path).unwrap(),
                    kind: FileChangeType::Changed,
                }],
            })
            .await;
        assert_eq!(unknown(), left, "after a change to {file}");
    }
}
