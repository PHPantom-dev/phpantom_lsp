//! The keys and names a framework's own calls, attributes and annotations
//! spell in strings.

use super::*;

#[test]
fn typed_receivers_do_not_record_function_only_keys_in_mixed_framework_projects() {
    let frameworks = ReceiverFrameworks {
        laravel: true,
        service_container: true,
        symfony: true,
        twig: true,
        yii: true,
        drupal: true,
        magento: true,
    };
    for kind in [
        StringKeyKind::WordPressHook,
        StringKeyKind::TempestView { relative: false },
        StringKeyKind::TempestView { relative: true },
    ] {
        assert!(!frameworks.enables(kind), "{kind:?}");
    }
    assert!(ReceiverClass::ViewFactory.names_any(|kind| frameworks.enables(kind)));
    assert!(ReceiverClass::ContainerLookup.names_any(|kind| frameworks.enables(kind)));
}

// ── Storage disk config-key spans ───────────────────────────────────

/// Every config-key span whose canonical path names a filesystem disk, with
/// its access flags, in source order.
fn storage_disk_keys(map: &SymbolMap) -> Vec<(String, bool, bool)> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::ConfigResource(LaravelConfigResource::StorageDisk),
                key,
                is_write,
                is_optional,
            } => Some((
                crate::laravel::resource_config_key(LaravelConfigResource::StorageDisk, key),
                *is_write,
                *is_optional,
            )),
            _ => None,
        })
        .collect()
}

#[cfg(feature = "laravel")]
#[test]
fn every_storage_disk_method_records_a_canonical_config_key() {
    for (method, is_write, is_optional) in [
        ("disk", false, false),
        ("fake", true, false),
        ("persistentFake", true, false),
        ("forgetDisk", false, true),
    ] {
        let php = format!("<?php\nStorage::{method}('archive');\n");
        let map = parse_and_extract(&php);
        assert_eq!(
            storage_disk_keys(&map),
            vec![(
                "filesystems.disks.archive".to_string(),
                is_write,
                is_optional,
            )],
            "Storage::{method}() should name the configured disk"
        );

        let offset = php.find("archive").unwrap() as u32;
        let span = map.lookup(offset).expect("disk name should have a span");
        assert_eq!(span.start, offset);
        assert_eq!(span.end, offset + "archive".len() as u32);
    }
}

#[cfg(feature = "laravel")]
#[test]
fn storage_disk_methods_select_reordered_named_arguments() {
    let php = r#"<?php
Storage::disk(name: 'archive');
Storage::fake(config: ['visibility' => 'private'], disk: 'testing');
Storage::persistentFake(config: [], disk: 'persistent');
Storage::forgetDisk(disk: 'forgotten');
"#;
    assert_eq!(
        storage_disk_keys(&parse_and_extract(php)),
        vec![
            ("filesystems.disks.archive".to_string(), false, false),
            ("filesystems.disks.testing".to_string(), true, false),
            ("filesystems.disks.persistent".to_string(), true, false,),
            ("filesystems.disks.forgotten".to_string(), false, true),
        ]
    );
}

#[cfg(feature = "laravel")]
#[test]
fn forget_disk_accepts_scalar_and_both_array_spellings() {
    let php = r#"<?php
Storage::forgetDisk('scalar');
Storage::forgetDisk(['archive', 'label' => 'backup', $dynamic, ...$more]);
Storage::forgetDisk(array('legacy', 'label' => 'cold', $dynamic));
"#;
    assert_eq!(
        storage_disk_keys(&parse_and_extract(php)),
        vec![
            ("filesystems.disks.scalar".to_string(), false, true),
            ("filesystems.disks.archive".to_string(), false, true),
            ("filesystems.disks.backup".to_string(), false, true),
            ("filesystems.disks.legacy".to_string(), false, true),
            ("filesystems.disks.cold".to_string(), false, true),
        ]
    );
}

#[cfg(feature = "laravel")]
#[test]
fn fully_qualified_storage_facade_records_a_disk_key() {
    let php = r#"<?php
\Illuminate\Support\Facades\Storage::fake('archive');
\ILLUMINATE\SUPPORT\FACADES\STORAGE::DISK('backup');
"#;
    assert_eq!(
        storage_disk_keys(&parse_and_extract(php)),
        vec![
            ("filesystems.disks.archive".to_string(), true, false),
            ("filesystems.disks.backup".to_string(), false, false),
        ]
    );
}

#[cfg(feature = "laravel")]
#[test]
fn imported_storage_facade_names_work_without_matching_a_local_homonym() {
    let imported = r#"<?php
namespace App;
use Illuminate\Support\Facades\Storage;
Storage::disk('archive');
"#;
    assert_eq!(
        storage_disk_keys(&parse_and_extract_semantic(imported)),
        vec![("filesystems.disks.archive".to_string(), false, false,)]
    );

    let aliased = r#"<?php
namespace App;
use Illuminate\Support\Facades\Storage as LaravelStorage;
LaravelStorage::fake('testing');
"#;
    assert_eq!(
        storage_disk_keys(&parse_and_extract_semantic(aliased)),
        vec![("filesystems.disks.testing".to_string(), true, false,)]
    );

    let homonym = r#"<?php
namespace App;
class Storage {}
Storage::disk('local');
"#;
    assert!(storage_disk_keys(&parse_and_extract_semantic(homonym)).is_empty());

    let root_qualified = r#"<?php
namespace App;
\Storage::disk('root-alias');
"#;
    assert_eq!(
        storage_disk_keys(&parse_and_extract_semantic(root_qualified)),
        vec![("filesystems.disks.root-alias".to_string(), false, false,)]
    );
}

/// The completion side offers disk names for a group import, so the symbol
/// map has to record them there too — otherwise the name it inserts has no
/// hover, no definition and no references.
#[cfg(feature = "laravel")]
#[test]
fn group_imported_storage_facades_and_attributes_record_a_disk_key() {
    let facade = r#"<?php
namespace App;
use Illuminate\Support\Facades\{Cache, Storage as Disks};
Disks::disk('archive');
"#;
    assert_eq!(
        storage_disk_keys(&parse_and_extract_semantic(facade)),
        vec![("filesystems.disks.archive".to_string(), false, false)]
    );

    let attribute = r#"<?php
namespace App;
use Illuminate\Container\Attributes\{Config, Storage};
#[Storage('backup')]
class GroupImported {}
"#;
    assert_eq!(
        storage_disk_keys(&parse_and_extract_semantic(attribute)),
        vec![("filesystems.disks.backup".to_string(), false, false)]
    );
}

#[test]
fn unrelated_storage_classes_receivers_and_methods_name_no_disk() {
    for call in [
        "OtherStorage::disk('archive')",
        "StorageManager::disk('archive')",
        "\\Acme\\Storage::disk('archive')",
        "Storage::extend('archive', fn () => null)",
        "$storage->disk('archive')",
    ] {
        let map = parse_and_extract(&format!("<?php\n{call};\n"));
        assert!(
            storage_disk_keys(&map).is_empty(),
            "`{call}` should not name a Laravel storage disk"
        );
    }
}

#[test]
fn unreadable_storage_disk_arguments_name_no_disk() {
    for call in [
        "Storage::disk()",
        "Storage::disk('')",
        "Storage::disk($disk)",
        "Storage::disk('arch' . 'ive')",
        "Storage::disk(\"disk-{$id}\")",
        "Storage::disk(NAME: 'archive')",
        "Storage::fake(config: [], disk: $disk)",
        "Storage::fake(config: [], DISK: 'archive')",
        "Storage::forgetDisk([$disk, ...$more])",
    ] {
        let map = parse_and_extract(&format!("<?php\n{call};\n"));
        assert!(
            storage_disk_keys(&map).is_empty(),
            "`{call}` should not record a runtime-only disk name"
        );
    }
}

#[cfg(feature = "laravel")]
#[test]
fn storage_container_attribute_records_a_canonical_config_key() {
    let php = r#"<?php
use Illuminate\Container\Attributes\Storage;
#[Storage(disk: 'archive')]
class ImportedStorage {}
#[\Illuminate\Container\Attributes\Storage('backup')]
class QualifiedStorage {}
"#;
    assert_eq!(
        storage_disk_keys(&parse_and_extract(php)),
        vec![
            ("filesystems.disks.archive".to_string(), false, false),
            ("filesystems.disks.backup".to_string(), false, false),
        ]
    );
}

#[test]
fn unrelated_storage_attributes_name_no_disk() {
    let php = r#"<?php
use Illuminate\Container\Attributes\Config;
#[Storage(disk: 'local')]
class LocalHomonym {}
#[\Acme\Storage(disk: 'acme')]
class OtherNamespace {}
"#;
    assert!(storage_disk_keys(&parse_and_extract_semantic(php)).is_empty());
}

#[cfg(feature = "laravel")]
#[test]
fn generic_config_container_attribute_behavior_is_preserved() {
    let php = r#"<?php
use Illuminate\Container\Attributes\Config;
#[Config('app.name')]
class Service {}
"#;
    let map = parse_and_extract(php);
    assert!(map.spans.iter().any(|span| matches!(
        &span.kind,
        SymbolKind::StringKey {
            kind: StringKeyKind::Config,
            key,
            is_write: false,
            is_optional: false,
        } if key == "app.name"
    )));
}

#[cfg(feature = "laravel")]
#[test]
fn config_container_attribute_key_is_the_unescaped_value() {
    let php = r#"<?php
use Illuminate\Container\Attributes\Config;
#[Config('app.it\'s')]
class Service {}
"#;
    let map = parse_and_extract(php);
    let keys: Vec<&str> = map
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::Config,
                key,
                ..
            } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(keys, ["app.it's"]);
}

// ── Direct config-backed resource spans ───────────────────────────

fn resource_keys(map: &SymbolMap, resource: LaravelConfigResource) -> Vec<(String, bool, bool)> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::ConfigResource(span_resource),
                key,
                is_write,
                is_optional,
            } if *span_resource == resource => Some((key.clone(), *is_write, *is_optional)),
            _ => None,
        })
        .collect()
}

#[cfg(feature = "laravel")]
#[test]
fn every_direct_resource_trigger_emits_its_short_name() {
    for (php, resource, expected) in [
        (
            "<?php auth('web');",
            LaravelConfigResource::AuthGuard,
            "web",
        ),
        (
            "<?php Auth::guard('admin');",
            LaravelConfigResource::AuthGuard,
            "admin",
        ),
        (
            "<?php Cache::store('redis');",
            LaravelConfigResource::CacheStore,
            "redis",
        ),
        (
            "<?php Log::channel('daily');",
            LaravelConfigResource::LogChannel,
            "daily",
        ),
        (
            "<?php DB::connection('mysql');",
            LaravelConfigResource::DatabaseConnection,
            "mysql",
        ),
        (
            "<?php Queue::connection('sqs');",
            LaravelConfigResource::QueueConnection,
            "sqs",
        ),
        (
            "<?php Mail::mailer('postmark');",
            LaravelConfigResource::Mailer,
            "postmark",
        ),
        (
            "<?php Broadcast::connection('pusher');",
            LaravelConfigResource::BroadcastConnection,
            "pusher",
        ),
    ] {
        assert_eq!(
            resource_keys(&parse_and_extract(php), resource),
            vec![(expected.to_string(), false, false)],
            "{php}"
        );
    }
}

#[cfg(feature = "laravel")]
#[test]
fn log_stack_emits_only_literal_values_from_both_array_spellings() {
    for php in [
        "<?php Log::stack(['daily', 'fallback' => 'stderr', $dynamic, ...$more]);",
        "<?php Log::stack(array('daily', 'fallback' => 'stderr', $dynamic));",
    ] {
        assert_eq!(
            resource_keys(&parse_and_extract(php), LaravelConfigResource::LogChannel),
            vec![
                ("daily".to_string(), false, false),
                ("stderr".to_string(), false, false),
            ]
        );
    }
    assert!(
        resource_keys(
            &parse_and_extract("<?php Log::stack('daily');"),
            LaravelConfigResource::LogChannel,
        )
        .is_empty()
    );
}

#[cfg(feature = "laravel")]
#[test]
fn every_resource_container_attribute_selects_its_declared_parameter() {
    for (attribute, argument, resource) in [
        ("Auth", "guard", LaravelConfigResource::AuthGuard),
        ("Authenticated", "guard", LaravelConfigResource::AuthGuard),
        ("Cache", "store", LaravelConfigResource::CacheStore),
        ("Log", "channel", LaravelConfigResource::LogChannel),
        ("Storage", "disk", LaravelConfigResource::StorageDisk),
        (
            "Database",
            "connection",
            LaravelConfigResource::DatabaseConnection,
        ),
        (
            "DB",
            "connection",
            LaravelConfigResource::DatabaseConnection,
        ),
    ] {
        let php = format!(
            "<?php #[\\Illuminate\\Container\\Attributes\\{attribute}(ignored: 'bad', {argument}: 'named')] class Service {{}}"
        );
        assert_eq!(
            resource_keys(&parse_and_extract(&php), resource),
            vec![("named".to_string(), false, false)],
            "{attribute}"
        );
    }
}

#[test]
fn resource_named_parameters_are_case_sensitive() {
    let php = r#"<?php
Auth::guard(NAME: 'bad');
Log::stack(CHANNELS: ['bad']);
Route::middleware(MIDDLEWARE: 'auth:bad');
#[\Illuminate\Container\Attributes\Cache(STORE: 'bad')]
class Service {}
"#;
    let map = parse_and_extract(php);
    assert!(map.spans.iter().all(|span| !matches!(
        &span.kind,
        SymbolKind::StringKey {
            kind: StringKeyKind::ConfigResource(_),
            ..
        }
    )));
}

#[test]
fn a_bare_contextual_attribute_without_a_laravel_import_is_not_a_resource() {
    let map = parse_and_extract("<?php #[Cache(store: 'memory')] class Service {}");
    assert!(resource_keys(&map, LaravelConfigResource::CacheStore).is_empty());
}

#[cfg(feature = "laravel")]
#[test]
fn auth_middleware_emits_each_guard_and_preserves_can_abilities() {
    let php = r#"<?php
Route::middleware(
    options: ['ignored'],
    middleware: [
        'auth:web,admin',
        'label' => 'auth:api',
        'can:update,post',
        'AUTH:invalid',
        'CAN:invalid',
    ],
);
"#;
    let map = parse_and_extract(php);
    assert_eq!(
        resource_keys(&map, LaravelConfigResource::AuthGuard),
        vec![
            ("web".to_string(), false, false),
            ("admin".to_string(), false, false),
            ("api".to_string(), false, false),
        ]
    );
    assert!(map.spans.iter().any(|span| matches!(
        &span.kind,
        SymbolKind::StringKey {
            kind: StringKeyKind::GateAbility,
            key,
            ..
        } if key == "update"
    )));
    for guard in ["web", "admin", "api"] {
        let offset = php.find(guard).unwrap() as u32;
        let span = map.lookup(offset).expect("guard should have a span");
        assert_eq!(&php[span.start as usize..span.end as usize], guard);
    }
}

#[cfg(feature = "laravel")]
#[test]
fn auth_middleware_skips_variadic_values_in_both_array_spellings() {
    let php = r#"<?php
Route::middleware(['auth:web', ...$modern]);
Route::middleware(array('label' => 'auth:api', ...$legacy));
"#;
    assert_eq!(
        resource_keys(&parse_and_extract(php), LaravelConfigResource::AuthGuard,),
        vec![
            ("web".to_string(), false, false),
            ("api".to_string(), false, false),
        ]
    );
}

#[cfg(feature = "laravel")]
#[test]
fn a_route_middleware_chain_is_followed_only_within_the_depth_bound() {
    for (chain, expected) in [
        ("Route::get('/')", true),
        ("Route::get('/')->a()", true),
        ("Route::get('/')->a()->b()->c()", true),
        ("Route::get('/')->a()->b()->c()->d()", false),
        ("$router->get('/')", false),
    ] {
        let php = format!("<?php\n{chain}->middleware('auth:web');\n");
        assert_eq!(
            !resource_keys(&parse_and_extract(&php), LaravelConfigResource::AuthGuard,).is_empty(),
            expected,
            "{chain}"
        );
    }
}

#[cfg(feature = "laravel")]
#[test]
fn semantic_facade_aliases_cover_every_resource_and_reject_local_homonyms() {
    let php = r#"<?php
namespace App;
use Illuminate\Support\Facades\Auth as LaravelAuth;
use Illuminate\Support\Facades\Cache as LaravelCache;
use Illuminate\Support\Facades\Log as LaravelLog;
use Illuminate\Support\Facades\Storage as LaravelStorage;
use Illuminate\Support\Facades\DB as LaravelDB;
use Illuminate\Support\Facades\Queue as LaravelQueue;
use Illuminate\Support\Facades\Mail as LaravelMail;
use Illuminate\Support\Facades\Broadcast as LaravelBroadcast;
class Auth {} class Cache {} class Log {} class Storage {}
class DB {} class Queue {} class Mail {} class Broadcast {}
LaravelAuth::guard(name: 'admin');
LaravelCache::store(name: 'redis');
LaravelLog::stack(channel: 'ignored', channels: ['daily', 'stderr']);
LaravelStorage::fake(config: [], disk: 'testing');
LaravelDB::connection(name: 'mysql');
LaravelQueue::connection(name: 'sqs');
LaravelMail::mailer(name: 'postmark');
LaravelBroadcast::connection(name: 'pusher');
Auth::guard('bad'); Cache::store('bad'); Log::channel('bad'); Storage::disk('bad');
DB::connection('bad'); Queue::connection('bad'); Mail::mailer('bad'); Broadcast::connection('bad');
"#;
    let map = parse_and_extract_semantic(php);
    for (resource, expected) in [
        (LaravelConfigResource::AuthGuard, vec!["admin"]),
        (LaravelConfigResource::CacheStore, vec!["redis"]),
        (LaravelConfigResource::LogChannel, vec!["daily", "stderr"]),
        (LaravelConfigResource::StorageDisk, vec!["testing"]),
        (LaravelConfigResource::DatabaseConnection, vec!["mysql"]),
        (LaravelConfigResource::QueueConnection, vec!["sqs"]),
        (LaravelConfigResource::Mailer, vec!["postmark"]),
        (LaravelConfigResource::BroadcastConnection, vec!["pusher"]),
    ] {
        assert_eq!(
            resource_keys(&map, resource)
                .iter()
                .map(|(key, _, _)| key.as_str())
                .collect::<Vec<_>>(),
            expected,
            "{resource:?}"
        );
    }
}

#[cfg(feature = "laravel")]
#[test]
fn semantic_attribute_aliases_select_named_arguments_and_reject_homonyms() {
    let php = r#"<?php
namespace App;
use Illuminate\Container\Attributes\Auth as LaravelAuth;
use Illuminate\Container\Attributes\Cache as LaravelCache;
use Illuminate\Container\Attributes\Log as LaravelLog;
use Illuminate\Container\Attributes\Storage as LaravelStorage;
use Illuminate\Container\Attributes\Database as LaravelDatabase;
class Storage {}
#[LaravelAuth(guard: 'admin')]
#[LaravelCache(memo: true, store: 'redis')]
#[LaravelLog(name: 'prefixed', channel: 'daily')]
#[LaravelStorage(disk: 's3')]
#[LaravelDatabase(connection: 'mysql')]
class Service {}
#[Storage(disk: 'bad')] class OtherService {}
"#;
    let map = parse_and_extract_semantic(php);
    for (resource, expected) in [
        (LaravelConfigResource::AuthGuard, "admin"),
        (LaravelConfigResource::CacheStore, "redis"),
        (LaravelConfigResource::LogChannel, "daily"),
        (LaravelConfigResource::StorageDisk, "s3"),
        (LaravelConfigResource::DatabaseConnection, "mysql"),
    ] {
        assert_eq!(
            resource_keys(&map, resource),
            vec![(expected.to_string(), false, false)],
            "{resource:?}"
        );
    }
}

#[cfg(feature = "laravel")]
#[test]
fn semantic_route_middleware_accepts_aliases_and_fqns_but_rejects_homonyms() {
    let php = r#"<?php
namespace App;
use Illuminate\Support\Facades\Route as LaravelRoute;
class Route {}
LaravelRoute::middleware(options: [], middleware: 'auth:web');
\Illuminate\Support\Facades\Route::middleware('auth:admin');
LaravelRoute::get('/')->middleware(['auth:api']);
Route::middleware('auth:bad-static');
Route::get('/local')->middleware('auth:bad-chain');
"#;
    assert_eq!(
        resource_keys(
            &parse_and_extract_semantic(php),
            LaravelConfigResource::AuthGuard,
        ),
        vec![
            ("web".to_string(), false, false),
            ("admin".to_string(), false, false),
            ("api".to_string(), false, false),
        ]
    );
}

#[cfg(feature = "laravel")]
#[test]
fn semantic_auth_helper_preserves_global_fallback_and_rejects_shadows() {
    let global_fallback = r#"<?php
namespace App;
use function auth as laravel_auth;
auth('web');
\auth('admin');
laravel_auth('api');
"#;
    assert_eq!(
        resource_keys(
            &parse_and_extract_semantic(global_fallback),
            LaravelConfigResource::AuthGuard,
        ),
        vec![
            ("web".to_string(), false, false),
            ("admin".to_string(), false, false),
            ("api".to_string(), false, false),
        ]
    );

    for shadowed in [
        "<?php namespace App; function auth() {} auth('bad');",
        "<?php namespace App; function & auth() {} auth('bad');",
        "<?php namespace App; use function Vendor\\auth; auth('bad');",
        "<?php namespace App; use function Vendor\\helper as auth; auth('bad');",
    ] {
        assert!(
            resource_keys(
                &parse_and_extract_semantic(shadowed),
                LaravelConfigResource::AuthGuard,
            )
            .is_empty(),
            "{shadowed}"
        );
    }
}

// ── Container binding key spans ────────────────────────────────────

/// Every `ContainerBinding` key the map records, with whether the call
/// registers it, in source order.
fn container_keys(map: &SymbolMap) -> Vec<(String, bool)> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::ContainerBinding,
                key,
                is_write,
                ..
            } => Some((key.clone(), *is_write)),
            _ => None,
        })
        .collect()
}

#[cfg(feature = "laravel")]
#[test]
fn a_container_key_is_read_from_every_spelling_of_the_call() {
    for call in [
        "app('payments')",
        "resolve('payments')",
        "app()->make('payments')",
        "App::make('payments')",
        "\\Illuminate\\Support\\Facades\\App::makeWith('payments', [])",
        "$this->app->make('payments')",
        "$app->bound('payments')",
    ] {
        let map = parse_and_extract(&format!("<?php\n{call};\n"));
        assert_eq!(
            container_keys(&map),
            vec![("payments".to_string(), false)],
            "`{call}` should name a container key"
        );
    }
}

#[cfg(feature = "laravel")]
#[test]
fn a_registration_marks_the_key_it_declares() {
    for call in [
        "$this->app->bind('payments', Gateway::class)",
        "$this->app->bindIf('payments', Gateway::class)",
        "$this->app->singleton('payments', $factory)",
        "$this->app->singletonIf('payments', $factory)",
        "$this->app->scoped('payments', $factory)",
        "$this->app->scopedIf('payments', $factory)",
        "$this->app->instance('payments', $gateway)",
        // `alias()` names the key it introduces second.
        "$app->alias(Gateway::class, 'payments')",
    ] {
        let map = parse_and_extract(&format!("<?php\n{call};\n"));
        assert_eq!(
            container_keys(&map),
            vec![("payments".to_string(), true)],
            "`{call}` should declare the key"
        );
    }
}

/// `extend()` decorates whatever the key already holds, so it needs the key
/// to exist rather than introducing it.  `resolved()` only asks a question
/// about it.
#[cfg(feature = "laravel")]
#[test]
fn decorating_or_querying_a_key_does_not_declare_it() {
    for call in [
        "$this->app->extend('payments', $decorator)",
        "$app->resolved('payments')",
    ] {
        let map = parse_and_extract(&format!("<?php\n{call};\n"));
        assert_eq!(
            container_keys(&map),
            vec![("payments".to_string(), false)],
            "`{call}` should read the key rather than declare it"
        );
    }
}

/// A container reached through the helper is only the container when the
/// helper is called with no arguments: `app('a')->make('b')` asks for `a` and
/// then calls `make` on whatever that is.
#[cfg(feature = "laravel")]
#[test]
fn a_helper_call_with_an_argument_is_not_the_container() {
    let map = parse_and_extract("<?php\napp('payments')->make('gateway');\n");
    assert_eq!(container_keys(&map), vec![("payments".to_string(), false)]);
}

/// The helper resolves the same written `\app()`, since a root-namespace
/// qualifier changes nothing about which function is called.
#[cfg(feature = "laravel")]
#[test]
fn a_root_qualified_helper_still_names_the_container() {
    let map = parse_and_extract("<?php\n\\app('payments');\n\\app()->make('gateway');\n");
    assert_eq!(
        container_keys(&map),
        vec![
            ("payments".to_string(), false),
            ("gateway".to_string(), false),
        ]
    );
}

/// Only a plain string literal names a key: a variable, a concatenation, and
/// an interpolation are all settled at runtime.
#[test]
fn a_key_that_is_not_a_literal_is_not_recorded() {
    for argument in ["$key", "'pay' . $suffix", "\"pay-{$id}\"", "Gateway::class"] {
        let map = parse_and_extract(&format!("<?php\napp({argument});\n"));
        assert!(
            container_keys(&map).is_empty(),
            "`app({argument})` should name no key"
        );
    }
}

/// A method the container does not have is not a container call, even on the
/// container itself.
#[test]
fn an_unrelated_method_on_the_container_names_no_key() {
    let map = parse_and_extract("<?php\n$this->app->runningInConsole('payments');\n");
    assert!(container_keys(&map).is_empty());
}

/// The `App` facade is the static spelling of the same calls; another facade
/// with the same method name is not.
#[cfg(feature = "laravel")]
#[test]
fn only_the_app_facade_names_container_keys_statically() {
    let map = parse_and_extract("<?php\nApp::make('payments');\n");
    assert_eq!(container_keys(&map), vec![("payments".to_string(), false)]);

    let map = parse_and_extract("<?php\nCache::make('payments');\n");
    assert!(container_keys(&map).is_empty());
}

/// `make()` and `bind()` are far too ordinary as method names to claim on
/// sight, so the receiver has to read as the container.
#[test]
fn a_container_method_needs_a_container_receiver() {
    for receiver in ["$builder", "$this->factory", "Cache::store()"] {
        let map = parse_and_extract(&format!("<?php\n{receiver}->make('payments');\n"));
        assert!(
            container_keys(&map).is_empty(),
            "`{receiver}->make(…)` should not be read as a container lookup"
        );
    }
}

/// A container argument spelled as a class name resolves on its own, without
/// the binding table, so it is a class reference rather than a key.
#[test]
fn a_class_name_argument_is_not_a_container_key() {
    let map = parse_and_extract("<?php\napp('App\\\\Payments\\\\Gateway');\n");
    assert!(container_keys(&map).is_empty());
}

// ── Authorization ability spans ─────────────────────────────────────

/// Every `GateAbility` key the map records, in source order.
fn ability_keys(map: &SymbolMap) -> Vec<String> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::GateAbility,
                key,
                ..
            } => Some(key.clone()),
            _ => None,
        })
        .collect()
}

/// `->can()` is far too ordinary a method name to claim on sight, so the
/// receiver has to read as the authenticated user for the string to count.
#[cfg(feature = "laravel")]
#[test]
fn can_is_an_ability_check_only_on_a_user_like_receiver() {
    for (receiver, expected) in [
        ("$user", true),
        ("$adminUser", true),
        ("$this->user", true),
        ("$request->user()", true),
        ("auth()->user()", true),
        ("Auth::user()", true),
        ("$this->{$prop}", false),
        ("$permissions", false),
        ("$repo->rules()", false),
        ("Config::all()", false),
        ("[1, 2]", false),
        // A dynamic selector names no method we can read.
        ("$repo->{$method}()", false),
        ("Config::{$method}()", false),
    ] {
        let php = format!("<?php\n{receiver}->can('update-post', $post);\n");
        let map = parse_and_extract(&php);
        assert_eq!(
            !ability_keys(&map).is_empty(),
            expected,
            "`{receiver}->can(…)` should{} be read as an authorization check",
            if expected { "" } else { " not" }
        );
    }
}

/// The gate methods take either a single ability or a list of them, in both
/// array spellings.
#[cfg(feature = "laravel")]
#[test]
fn an_ability_list_records_one_span_per_entry() {
    for arg in ["['update', 'delete']", "array('update', 'delete')"] {
        let php = format!("<?php\nGate::any({arg}, $post);\n");
        let map = parse_and_extract(&php);
        assert_eq!(ability_keys(&map), vec!["update", "delete"], "for `{arg}`");
        // Each entry is checked against the same model.
        assert_eq!(map.gate_subjects.len(), 2, "for `{arg}`");
    }
}

/// A gate call naming nothing readable records no span rather than a partial
/// one.
#[test]
fn unreadable_gate_arguments_record_no_ability() {
    for call in [
        // No argument at all.
        "Gate::allows()",
        // A computed ability name.
        "Gate::allows($ability, $post)",
        // An empty name.
        "Gate::allows('', $post)",
        // A list whose entries are computed.
        "Gate::any([$ability], $post)",
        // A key-value array is not a list of abilities.
        "Gate::any(['a' => 'update'], $post)",
    ] {
        let php = format!("<?php\n{call};\n");
        assert!(
            ability_keys(&parse_and_extract(&php)).is_empty(),
            "`{call}` should record no ability"
        );
    }
}

/// The model a check names is recorded so the ability can be judged against
/// that model's policy — as a class name, a variable, or a fresh instance.
#[cfg(feature = "laravel")]
#[test]
fn the_checked_model_is_recorded_in_each_spelling() {
    for (subject, text, is_static) in [
        ("Post::class", "Post", true),
        ("new Post", "Post", true),
        ("$post", "$post", false),
        // `static::class` names the enclosing class, which the diagnostic
        // resolves the same way it resolves the keyword anywhere else.
        ("static::class", "static", true),
    ] {
        let php = format!("<?php\nGate::allows('update', {subject});\n");
        let map = parse_and_extract(&php);
        assert_eq!(ability_keys(&map), vec!["update"], "for `{subject}`");
        let recorded = map
            .gate_subjects
            .first()
            .unwrap_or_else(|| panic!("`{subject}` should be recorded as the checked model"));
        assert_eq!(recorded.is_static, is_static, "for `{subject}`");
        assert_eq!(
            recorded.subject_text.as_str(mapped(&map, &php)),
            text,
            "for `{subject}`"
        );
    }
}

/// An argument that names no resolvable model leaves the ability judged
/// against the project-wide set instead.
#[cfg(feature = "laravel")]
#[test]
fn an_unresolvable_model_argument_is_not_recorded() {
    for subject in ["'post'", "[Post::class, $post]", "$post->id", "42"] {
        let php = format!("<?php\nGate::allows('update', {subject});\n");
        let map = parse_and_extract(&php);
        assert_eq!(ability_keys(&map), vec!["update"], "for `{subject}`");
        assert!(
            map.gate_subjects.is_empty(),
            "`{subject}` names no model to check against"
        );
    }
}

/// A chain rooted at the `Gate` facade is an authorization check however many
/// links it runs through — up to the bound that keeps the lookup linear.
#[cfg(feature = "laravel")]
#[test]
fn a_gate_chain_is_followed_to_its_root_within_the_depth_bound() {
    for (chain, expected) in [
        ("Gate::forUser($user)", true),
        ("Gate::forUser($user)->after($cb)", true),
        ("Gate::forUser($user)->a()->b()", true),
        // Beyond the bound the root is out of reach, which is the price of
        // not rescanning a long chain at every link.
        ("Gate::forUser($user)->a()->b()->c()->d()", false),
        // A chain that never reaches the facade is somebody else's `allows`.
        ("$policy->forUser($user)", false),
    ] {
        let php = format!("<?php\n{chain}->allows('update-post');\n");
        assert_eq!(
            !ability_keys(&parse_and_extract(&php)).is_empty(),
            expected,
            "`{chain}->allows(…)`"
        );
    }
}

/// `$this->authorizeForUser($user, 'ability', $model)` puts the user first,
/// shifting the ability and the model along by one.
#[cfg(feature = "laravel")]
#[test]
fn authorize_for_user_reads_its_shifted_arguments() {
    let php = "<?php\n$this->authorizeForUser($user, 'update-post', $post);\n";
    let map = parse_and_extract(php);
    assert_eq!(ability_keys(&map), vec!["update-post"]);
    assert_eq!(
        map.gate_subjects
            .first()
            .map(|s| s.subject_text.as_str(mapped(&map, php))),
        Some("$post")
    );

    // It is a trait method, so `$this` is the only receiver it has.
    let php = "<?php\n$gate->authorizeForUser($user, 'update-post', $post);\n";
    assert!(ability_keys(&parse_and_extract(php)).is_empty());
}

/// A route registration's `->can()` names an ability, but its second argument
/// is a route parameter rather than a model.
#[cfg(feature = "laravel")]
#[test]
fn a_route_can_records_the_ability_but_no_model() {
    let php = "<?php\nRoute::get('/posts/{post}', $action)->can('update', 'post');\n";
    let map = parse_and_extract(php);
    assert_eq!(ability_keys(&map), vec!["update"]);
    assert!(
        map.gate_subjects.is_empty(),
        "`'post'` is a route parameter, not a model"
    );
}

/// The `can:` middleware parameter carries the ability inside a larger
/// string, in either the single or the list spelling.
#[cfg(feature = "laravel")]
#[test]
fn the_can_middleware_parameter_is_read_from_its_string() {
    for arg in [
        "'can:update,post'",
        "['auth', 'can:update,post']",
        "array('can:update,post')",
    ] {
        let php = format!("<?php\nRoute::middleware({arg});\n");
        let map = parse_and_extract(&php);
        assert_eq!(ability_keys(&map), vec!["update"], "for `{arg}`");
        // The span covers only the ability, not the whole middleware string.
        let span = map
            .spans
            .iter()
            .find(|s| {
                matches!(
                    &s.kind,
                    SymbolKind::StringKey {
                        kind: StringKeyKind::GateAbility,
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(&php[span.start as usize..span.end as usize], "update");
    }
}

/// Middleware that is not a `can:` parameter records nothing.
#[cfg(feature = "laravel")]
#[test]
fn other_middleware_records_no_ability() {
    for arg in [
        "",
        "''",
        "'auth'",
        "$middleware",
        "'can:'",
        "['can:update', $x]",
    ] {
        let php = format!("<?php\nRoute::middleware({arg});\n");
        let expected: Vec<String> = if arg == "['can:update', $x]" {
            vec!["update".to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(
            ability_keys(&parse_and_extract(&php)),
            expected,
            "for `middleware({arg})`"
        );
    }
}

/// `Gate::define()` declares the ability it names, so its span is marked as a
/// write and never judged against the known set.
#[cfg(feature = "laravel")]
#[test]
fn a_gate_definition_is_recorded_as_a_write() {
    let php = "<?php\nGate::define('update-post', fn () => true);\n";
    let map = parse_and_extract(php);
    let span = map
        .spans
        .iter()
        .find(|s| {
            matches!(
                &s.kind,
                SymbolKind::StringKey {
                    kind: StringKeyKind::GateAbility,
                    ..
                }
            )
        })
        .expect("the definition should record its ability");
    match &span.kind {
        SymbolKind::StringKey { is_write, .. } => {
            assert!(*is_write, "a definition declares the ability it names")
        }
        other => panic!("expected a Laravel string key, got {other:?}"),
    }
    assert!(
        map.gate_subjects.is_empty(),
        "a definition is not bound to a model"
    );
}

// ── Broadened Laravel call sites ────────────────────────────────────

/// Every key of `kind` the map records, in source order.
fn string_keys_of(map: &SymbolMap, wanted: StringKeyKind) -> Vec<String> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey { kind, key, .. } if *kind == wanted => Some(key.clone()),
            _ => None,
        })
        .collect()
}

/// The signed-URL and redirect helpers name a route just as `route()` does,
/// whether they are reached through a facade or through the helper call that
/// returns the same object.
#[cfg(feature = "laravel")]
#[test]
fn a_route_name_is_read_from_every_helper_that_takes_one() {
    for call in [
        "URL::signedRoute('orders.show')",
        "URL::temporarySignedRoute('orders.show', 60)",
        "\\Illuminate\\Support\\Facades\\URL::route('orders.show')",
        "Redirect::route('orders.show')",
        "Redirect::signedRoute('orders.show')",
        "Response::redirectToRoute('orders.show')",
        "redirect()->route('orders.show')",
        "redirect()->temporarySignedRoute('orders.show', 60)",
        "url()->signedRoute('orders.show')",
        "response()->redirectToRoute('orders.show')",
    ] {
        let map = parse_and_extract(&format!("<?php\n{call};\n"));
        assert_eq!(
            string_keys_of(&map, StringKeyKind::Route),
            vec!["orders.show".to_string()],
            "`{call}` should name a route"
        );
    }
}

/// The route helpers are recognised by their receiver, so a same-named method
/// on an unrelated object is left alone.
#[test]
fn a_route_method_on_an_unrelated_receiver_names_nothing() {
    for call in [
        "$builder->route('orders.show')",
        // `redirect('/home')` returns the response, not the redirector.
        "redirect('/home')->route('orders.show')",
    ] {
        let map = parse_and_extract(&format!("<?php\n{call};\n"));
        assert!(
            string_keys_of(&map, StringKeyKind::Route).is_empty(),
            "`{call}` should name no route"
        );
    }
}

/// The "is the current route named …?" predicates are variadic, so every
/// argument names a route — and `$request->is()` reads URIs rather than
/// names, so it names none.
#[cfg(feature = "laravel")]
#[test]
fn every_argument_of_a_route_check_names_a_route() {
    let map = parse_and_extract("<?php\nRoute::is('admin.*', 'account.index');\n");
    assert_eq!(
        string_keys_of(&map, StringKeyKind::Route),
        vec!["admin.*".to_string(), "account.index".to_string()]
    );

    let map = parse_and_extract("<?php\n$request->routeIs('admin.*');\n");
    assert_eq!(
        string_keys_of(&map, StringKeyKind::Route),
        vec!["admin.*".to_string()]
    );

    let map = parse_and_extract("<?php\n$request->is('admin/*');\n");
    assert!(string_keys_of(&map, StringKeyKind::Route).is_empty());
}

/// A form request's `#[RedirectToRoute]` names the route a failed validation
/// bounces back to, but only where the file imports the Laravel attribute.
#[cfg(feature = "laravel")]
#[test]
fn a_redirect_to_route_attribute_names_a_route() {
    let imported = "<?php\nuse Illuminate\\Foundation\\Http\\Attributes\\RedirectToRoute;\n\
                    #[RedirectToRoute('login')]\nclass StoreRequest {}\n";
    assert_eq!(
        string_keys_of(&parse_and_extract(imported), StringKeyKind::Route),
        vec!["login".to_string()]
    );

    let qualified = "<?php\n#[\\Illuminate\\Foundation\\Http\\Attributes\\RedirectToRoute('login')]\n\
                     class StoreRequest {}\n";
    assert_eq!(
        string_keys_of(&parse_and_extract(qualified), StringKeyKind::Route),
        vec!["login".to_string()]
    );

    let unrelated = "<?php\n#[RedirectToRoute('login')]\nclass StoreRequest {}\n";
    assert!(
        string_keys_of(&parse_and_extract(unrelated), StringKeyKind::Route).is_empty(),
        "an attribute of the same name from elsewhere names no route"
    );
}

/// `getMany()` takes a list rather than one key, in either of the two
/// spellings the repository reads it in.
#[cfg(feature = "laravel")]
#[test]
fn get_many_names_every_config_key_it_lists() {
    let map = parse_and_extract("<?php\nConfig::getMany(['app.name', 'app.timezone' => 'UTC']);\n");
    assert_eq!(
        string_keys_of(&map, StringKeyKind::Config),
        vec!["app.name".to_string(), "app.timezone".to_string()]
    );

    let map = parse_and_extract("<?php\nconfig()->getMany(['app.name']);\n");
    assert_eq!(
        string_keys_of(&map, StringKeyKind::Config),
        vec!["app.name".to_string()]
    );
}

/// Every config key the map records, with whether the call declares it, in
/// source order.
#[cfg(feature = "laravel")]
fn config_keys_written(map: &SymbolMap) -> Vec<(String, bool)> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::Config,
                key,
                is_write,
                ..
            } => Some((key.clone(), *is_write)),
            _ => None,
        })
        .collect()
}

/// The array form of a `set()`-shaped call declares every key it lists: the
/// keys are on the left, and the value each is given says nothing.
#[cfg(feature = "laravel")]
#[test]
fn the_array_form_of_a_config_write_declares_every_key_it_lists() {
    for call in [
        "config(['app.name' => 'Acme', 'app.timezone' => 'UTC'])",
        "Config::set(['app.name' => 'Acme', 'app.timezone' => 'UTC'])",
        "config()->set(array('app.name' => 'Acme', 'app.timezone' => 'UTC'))",
    ] {
        let map = parse_and_extract(&format!("<?php\n{call};\n"));
        assert_eq!(
            config_keys_written(&map),
            vec![
                ("app.name".to_string(), true),
                ("app.timezone".to_string(), true),
            ],
            "`{call}` should declare both keys"
        );
    }
}

/// The single-key spellings are unchanged by the array form sharing their
/// path: `config('app.name')` still reads, and `set()` still writes.
#[cfg(feature = "laravel")]
#[test]
fn the_single_key_form_of_config_still_reads_and_writes() {
    assert_eq!(
        config_keys_written(&parse_and_extract("<?php\nconfig('app.name');\n")),
        vec![("app.name".to_string(), false)]
    );
    assert_eq!(
        config_keys_written(&parse_and_extract(
            "<?php\nConfig::set('app.name', 'Acme');\n"
        )),
        vec![("app.name".to_string(), true)]
    );
}

#[cfg(feature = "laravel")]
#[test]
fn runtime_config_writes_can_establish_an_entire_root() {
    for call in [
        "Config::set('filesystems', $settings)",
        "config(['filesystems' => $settings])",
    ] {
        assert_eq!(
            config_keys_written(&parse_and_extract(&format!("<?php\n{call};\n"))),
            vec![("filesystems".to_string(), true)],
            "source: {call}"
        );
    }
    assert!(config_keys_written(&parse_and_extract("<?php config('filesystems');")).is_empty());
}

/// `hasForLocale()` asks the same question of the same keys `has()` does.
#[cfg(feature = "laravel")]
#[test]
fn has_for_locale_names_a_translation_key() {
    let map = parse_and_extract("<?php\nLang::hasForLocale('messages.saved', 'da');\n");
    assert_eq!(
        string_keys_of(&map, StringKeyKind::Trans),
        vec!["messages.saved".to_string()]
    );
}

/// Both spellings of an environment read record the variable they name.
#[cfg(feature = "laravel")]
#[test]
fn an_environment_variable_is_read_from_both_spellings() {
    for call in [
        "env('APP_NAME')",
        "env('APP_NAME', 'Laravel')",
        "Env::get('APP_NAME')",
        "\\Illuminate\\Support\\Env::getOrFail('APP_NAME')",
    ] {
        let map = parse_and_extract(&format!("<?php\n{call};\n"));
        assert_eq!(
            string_keys_of(&map, StringKeyKind::Env),
            vec!["APP_NAME".to_string()],
            "`{call}` should name an environment variable"
        );
    }
}

/// The class names of the `Annotation` references in `map`, with the text
/// each span covers in `php`.
fn annotation_refs<'a>(map: &SymbolMap, php: &'a str) -> Vec<(String, &'a str)> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::ClassReference {
                name,
                context: ClassRefContext::Annotation,
                ..
            } => Some((
                name.to_string(),
                &php[span.start as usize..span.end as usize],
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn doctrine_annotations_name_their_classes() {
    let php = r#"<?php
/**
 * @ORM\Entity
 * @ORM\Table(name="users", indexes={@ORM\Index(columns={"a"}), @ORM\Index(name="@Fake")},
 *     uniqueConstraints={
 *         @ORM\UniqueConstraint(name="email")
 *     })
 */
final class User
{
    /**
     * @Route("/users", name="users")
     * @Block(admin_label = @Translation("Users"))
     */
    public function list() {}
}
"#;
    let map = parse_and_extract(php);
    let refs = annotation_refs(&map, php);
    let names: Vec<&str> = refs.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "ORM\\Entity",
            "ORM\\Table",
            "ORM\\Index",
            "ORM\\Index",
            "ORM\\UniqueConstraint",
            "Route",
            "Block",
            "Translation",
        ]
    );
    for (name, text) in &refs {
        assert_eq!(name, text, "the span covers the name, without the `@`");
    }
}

#[test]
fn phpdoc_and_lowercase_tags_are_not_annotations() {
    let php = r#"<?php
/**
 * @param string $name
 * @phpstan-param non-empty-string $name
 * @psalm-pure
 * @group slow
 * @todo something @Later
 * @see Other
 * @inheritDoc
 */
function f(string $name) {}
"#;
    let map = parse_and_extract(php);
    assert!(
        annotation_refs(&map, php).is_empty(),
        "{:?}",
        annotation_refs(&map, php)
    );
}
