use std::path::Path;

use crate::Backend;
use crate::test_fixtures::write_file;

/// A project that installs `drupal/core` into `web/core` the way
/// `composer/installers` does, and links a module of its own in through a
/// path repository.
fn write_project(root: &Path) {
    write_file(
        &root.join("composer.json"),
        r#"{
            "require": { "drupal/core": "*", "acme/own": "*" },
            "autoload": { "psr-4": { "App\\": "src/" } }
        }"#,
    );
    write_file(
        &root.join("vendor/composer/installed.json"),
        r#"{ "packages": [
            {
                "name": "drupal/core",
                "type": "drupal-core",
                "install-path": "../../web/core",
                "autoload": { "psr-4": { "Drupal\\Core\\": "lib/Drupal/Core" } }
            },
            {
                "name": "acme/own",
                "dist": { "type": "path" },
                "transport-options": { "symlink": true },
                "install-path": "../../modules/own",
                "autoload": { "psr-4": { "Acme\\Own\\": "src/" } }
            }
        ] }"#,
    );
    write_file(
        &root.join("web/core/lib/Drupal/Core/Widget.php"),
        "<?php\nnamespace Drupal\\Core;\nclass Widget {\n    public function render(): string { return ''; }\n}\n",
    );
    write_file(
        &root.join("web/core/lib/Drupal/Core/Gadget.php"),
        "<?php\nnamespace Drupal\\Core;\nclass Gadget {\n    public function show(Widget $widget): void { $widget->render(); }\n}\n",
    );
    write_file(
        &root.join("modules/own/src/Thing.php"),
        "<?php\nnamespace Acme\\Own;\nclass Thing {\n    public function show(\\Drupal\\Core\\Widget $widget): void { $widget->render(); }\n}\n",
    );
    write_file(
        &root.join("src/Page.php"),
        "<?php\nnamespace App;\nclass Page {\n    public function show(\\Drupal\\Core\\Widget $widget): void { $widget->render(); }\n}\n",
    );
}

async fn indexed(root: &Path) -> Backend {
    let backend = Backend::new_test();
    *backend.workspace.workspace_root.write() = Some(root.to_path_buf());
    let package = crate::composer::read_composer_package(root);
    backend
        .discover_workspace_symbols(root, Default::default(), package, None)
        .await;
    backend.ensure_workspace_indexed();
    backend
}

fn uri(root: &Path, path: &str) -> String {
    crate::util::path_to_uri(&root.join(path))
}

#[tokio::test]
async fn an_installed_package_file_keeps_no_parse_once_indexed() {
    let dir = tempfile::tempdir().unwrap();
    write_project(dir.path());
    let backend = indexed(dir.path()).await;

    let widget = uri(dir.path(), "web/core/lib/Drupal/Core/Widget.php");
    assert!(backend.symbol_map_for(&widget).is_none());
    assert!(backend.dormant_files.read().contains(&widget));
    assert!(
        backend.find_or_load_class("Drupal\\Core\\Widget").is_some(),
        "its classes still resolve"
    );

    // The project's own code, and a package it links in from its own
    // tree, stay resident.
    for own in ["src/Page.php", "modules/own/src/Thing.php"] {
        assert!(
            backend.symbol_map_for(&uri(dir.path(), own)).is_some(),
            "{own}"
        );
    }
}

#[cfg(feature = "laravel")]
#[tokio::test]
async fn a_search_reads_a_dormant_file_again() {
    let dir = tempfile::tempdir().unwrap();
    write_project(dir.path());
    let backend = indexed(dir.path()).await;
    let gadget = uri(dir.path(), "web/core/lib/Drupal/Core/Gadget.php");
    assert!(backend.symbol_map_for(&gadget).is_none());

    let found: Vec<String> = backend
        .user_file_symbol_maps_for_methods(&["render"])
        .into_iter()
        .map(|(uri, _)| uri)
        .collect();

    assert!(found.contains(&gadget), "{found:?}");
    assert!(
        found.contains(&uri(dir.path(), "src/Page.php")),
        "{found:?}"
    );
    assert!(backend.symbol_map_for(&gadget).is_some());
    assert!(!backend.dormant_files.read().contains(&gadget));
}

#[tokio::test]
async fn a_refreshed_index_leaves_dormant_files_asleep() {
    let dir = tempfile::tempdir().unwrap();
    write_project(dir.path());
    let backend = indexed(dir.path()).await;

    backend.ensure_workspace_indexed();

    let widget = uri(dir.path(), "web/core/lib/Drupal/Core/Widget.php");
    assert!(backend.symbol_map_for(&widget).is_none());
    assert!(backend.dormant_files.read().contains(&widget));
}

/// Core's plugin managers and plugin classes go to sleep like the rest of
/// core, and the plugin index still reads them.
#[cfg(feature = "drupal")]
#[tokio::test]
async fn dormant_plugin_classes_still_declare_their_plugins() {
    let dir = tempfile::tempdir().unwrap();
    write_project(dir.path());
    let manager = "web/core/lib/Drupal/Core/Block/BlockManager.php";
    let plugin = "web/core/modules/system/src/Plugin/Block/SystemBrandingBlock.php";
    for (path, content) in [
        ("web/core/lib/Drupal.php", "<?php\nclass Drupal {}\n"),
        (
            "web/core/lib/Drupal/Component/Plugin/PluginManagerInterface.php",
            "<?php\nnamespace Drupal\\Component\\Plugin;\ninterface PluginManagerInterface {}\n",
        ),
        (
            "web/core/lib/Drupal/Component/Plugin/Attribute/AttributeInterface.php",
            "<?php\nnamespace Drupal\\Component\\Plugin\\Attribute;\ninterface AttributeInterface {}\n",
        ),
        (
            "web/core/lib/Drupal/Core/Plugin/DefaultPluginManager.php",
            "<?php\nnamespace Drupal\\Core\\Plugin;\nclass DefaultPluginManager implements \\Drupal\\Component\\Plugin\\PluginManagerInterface {}\n",
        ),
        (
            "web/core/lib/Drupal/Core/Block/Attribute/Block.php",
            "<?php\nnamespace Drupal\\Core\\Block\\Attribute;\n#[\\Attribute(\\Attribute::TARGET_CLASS)]\nclass Block implements \\Drupal\\Component\\Plugin\\Attribute\\AttributeInterface {\n    public function __construct(public readonly string $id) {}\n}\n",
        ),
        (
            manager,
            "<?php\nnamespace Drupal\\Core\\Block;\nuse Drupal\\Core\\Block\\Attribute\\Block;\nuse Drupal\\Core\\Plugin\\DefaultPluginManager;\nclass BlockManager extends DefaultPluginManager {\n    public function __construct(\\Traversable $namespaces, $module_handler) {\n        parent::__construct('Plugin/Block', $namespaces, $module_handler, BlockPluginInterface::class, Block::class, 'Drupal\\Core\\Block\\Annotation\\Block');\n    }\n}\n",
        ),
        (
            plugin,
            "<?php\nnamespace Drupal\\system\\Plugin\\Block;\nuse Drupal\\Core\\Block\\Attribute\\Block;\n#[Block(id: 'system_branding_block')]\nclass SystemBrandingBlock {}\n",
        ),
    ] {
        write_file(&dir.path().join(path), content);
    }
    let backend = indexed(dir.path()).await;
    for path in [manager, plugin] {
        assert!(
            backend
                .dormant_files
                .read()
                .contains(&uri(dir.path(), path)),
            "{path}"
        );
    }

    assert_eq!(
        backend.drupal_plugin_ids("Drupal\\Core\\Block\\BlockManager"),
        ["system_branding_block"]
    );
}

/// What a test module's entity class declares outlives its parse: test code
/// sees the entity type before anything wakes the file.
#[cfg(feature = "drupal")]
#[tokio::test]
async fn a_dormant_test_module_still_declares_its_entity_types() {
    let dir = tempfile::tempdir().unwrap();
    write_project(dir.path());
    write_file(
        &dir.path().join("web/core/lib/Drupal.php"),
        "<?php\nclass Drupal {}\n",
    );
    let entity = "web/core/modules/config/tests/config_test/src/Entity/ConfigTest.php";
    write_file(
        &dir.path().join(entity),
        "<?php\nnamespace Drupal\\config_test\\Entity;\n/**\n * @ConfigEntityType(\n *   id = \"config_test\",\n * )\n */\nclass ConfigTest {}\n",
    );
    let backend = indexed(dir.path()).await;
    let entity = uri(dir.path(), entity);
    assert!(backend.dormant_files.read().contains(&entity));

    let test = uri(
        dir.path(),
        "web/core/modules/config/tests/src/Functional/ConfigTest.php",
    );
    let found = backend.drupal_entity_types_seen_from("config_test", Some(&test));
    assert_eq!(
        found.first().map(|(class, _)| class.as_str()),
        Some("Drupal\\config_test\\Entity\\ConfigTest"),
        "{found:?}"
    );
    assert!(
        backend
            .drupal_entity_types_seen_from("config_test", Some(&uri(dir.path(), "src/Page.php")))
            .is_empty()
    );
}

fn sleeping_workspace(root: &Path) -> Backend {
    let backend = Backend::new_test_with_workspace(root.to_path_buf(), Vec::new());
    backend.set_config(toml::from_str("[indexing]\nsleep-workspace-files = true\n").unwrap());
    backend
}

#[test]
fn only_closed_project_files_sleep_and_a_lookup_wakes_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    let backend = sleeping_workspace(&root);
    let paths = [
        "project/Cold.php",
        "project/Open.php",
        "project-copy/Other.php",
    ];
    let batch: Vec<_> = paths
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let path = dir.path().join(file);
            write_file(&path, &format!("<?php class OnDisk{i} {{}}"));
            (crate::util::path_to_uri(&path), path)
        })
        .collect();
    let closed = &batch[0].0;
    let open = &batch[1].0;
    let unsaved = "<?php class InMemory {}";
    backend
        .open_files
        .write()
        .insert(open.clone(), std::sync::Arc::new(unsaved.to_string()));
    backend.update_ast(open, unsaved);
    backend.parse_paths_parallel_with_progress(&batch, None);
    assert!(backend.dormant_files.read().contains(closed));
    assert!(backend.symbol_map_for(closed).is_none());
    assert!(
        backend
            .symbol_map_for(open)
            .unwrap()
            .matches_source(unsaved)
    );
    assert!(!backend.dormant_files.read().contains(open));
    assert!(backend.symbol_map_for(&batch[2].0).is_some());
    backend.wake_dormant_files([closed.as_str()]);
    assert!(backend.symbol_map_for(closed).is_some());
    assert!(!backend.dormant_files.read().contains(closed));
}

#[test]
fn analysis_without_a_reference_index_keeps_workspace_maps() {
    let dir = tempfile::tempdir().unwrap();
    let mut backend = sleeping_workspace(dir.path());
    backend.state_mut().skip_reference_index = true;
    let path = dir.path().join("Example.php");
    write_file(&path, "<?php class Example {}");
    let uri = crate::util::path_to_uri(&path);
    backend.parse_paths_parallel_with_progress(&[(uri.clone(), path)], None);
    assert!(backend.symbol_map_for(&uri).is_some());
    assert!(!backend.dormant_files.read().contains(&uri));
}

#[cfg(feature = "laravel")]
#[test]
fn an_index_refresh_keeps_the_callers_of_an_already_open_view() {
    let dir = tempfile::tempdir().unwrap();
    let backend = sleeping_workspace(dir.path());
    let view = "resources/views/shop.blade.php";
    let template = "{{ $item->name }}";
    write_file(&dir.path().join(view), template);
    let target = uri(dir.path(), view);
    backend
        .open_files
        .write()
        .insert(target.clone(), std::sync::Arc::new(template.to_string()));
    backend.update_ast(&target, template);
    let cases = [
        (
            "app/Controller.php",
            "<?php view('shop', ['item' => new Item()]);",
        ),
        ("app/Item.php", "<?php class Item { public string $name; }"),
        ("resources/views/footer.blade.php", "<footer>Text</footer>"),
    ];
    let batch: Vec<_> = cases
        .iter()
        .map(|(name, source)| {
            let path = dir.path().join(name);
            write_file(&path, source);
            (crate::util::path_to_uri(&path), path)
        })
        .collect();
    backend.parse_paths_parallel_with_progress(&batch, None);
    assert!(backend.dormant_files.read().contains(&batch[1].0));
    assert!(backend.symbol_map_for(&batch[0].0).is_some());
    assert!(backend.symbol_map_for(&batch[2].0).is_some());
    backend.refresh_blade_injected_vars();
    assert!(
        backend
            .blade_virtual_php(&target)
            .unwrap()
            .contains("Item $item")
    );
}

#[test]
fn a_named_argument_finds_its_parameter_in_a_sleeping_file() {
    let dir = tempfile::tempdir().unwrap();
    let backend = sleeping_workspace(dir.path());
    let callee = dir.path().join("Service.php");
    write_file(
        &callee,
        "<?php\nclass Service\n{\n    public function run(int $limit): void {}\n}\n",
    );
    let callee_uri = crate::util::path_to_uri(&callee);
    backend.parse_paths_parallel_with_progress(&[(callee_uri.clone(), callee)], None);
    assert!(backend.dormant_files.read().contains(&callee_uri));

    let caller = uri(dir.path(), "Caller.php");
    let source = "<?php\nfunction f(Service $s): void { $s->run(limit: 1); }\n";
    backend
        .open_files
        .write()
        .insert(caller.clone(), std::sync::Arc::new(source.to_string()));
    backend.update_ast(&caller, source);
    let column = source.lines().nth(1).unwrap().find("limit:").unwrap() as u32 + 1;
    let locations = backend.resolve_definition(
        &caller,
        source,
        tower_lsp_server::gen_lsp_types::Position::new(1, column),
    );
    assert_eq!(locations.len(), 1);
    assert_eq!(locations[0].uri.as_str(), callee_uri);
    assert_eq!(
        locations[0].range.start,
        tower_lsp_server::gen_lsp_types::Position::new(3, 28)
    );
}

#[test]
fn a_file_the_class_index_names_but_cannot_read_is_not_a_discovery() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_file(&root.join("src/Kept.php"), "<?php class Kept {}");
    let backend = Backend::new_test_with_workspace(root.to_path_buf(), Vec::new());
    let kept = crate::util::path_to_uri(&root.join("src/Kept.php"));
    let gone = crate::util::path_to_uri(&root.join("src/Gone.php"));
    backend
        .symbols
        .fqn_uri_index
        .write()
        .insert("Gone", gone.clone());

    backend.ensure_workspace_indexed();
    assert!(backend.indexed_any([&kept]));
    assert!(!backend.indexed_any([&gone]));

    backend.ensure_workspace_indexed();
    assert!(!backend.indexed_any([&gone]));
}

#[cfg(feature = "wordpress")]
#[test]
fn a_file_that_fires_and_uses_hooks_sleeps_and_its_hooks_are_still_found() {
    let dir = tempfile::tempdir().unwrap();
    let backend = sleeping_workspace(dir.path());
    let path = dir.path().join("plugin.php");
    write_file(
        &path,
        "<?php\ndo_action('acme_ready');\nadd_action('acme_ready', 'acme_start');\n",
    );
    let uri = crate::util::path_to_uri(&path);
    backend.parse_paths_parallel_with_progress(&[(uri.clone(), path)], None);
    assert!(backend.dormant_files.read().contains(&uri));

    let lines = |locations: Vec<tower_lsp_server::gen_lsp_types::Location>| {
        locations
            .into_iter()
            .map(|location| location.range.start.line)
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(backend.wordpress_hook_definitions("acme_ready")), [1]);
    assert_eq!(
        lines(backend.wordpress_hook_references("acme_ready", false, false)),
        [2]
    );
}

/// What the route files declare stays known while they sleep.
#[cfg(feature = "laravel")]
mod closed_route_files {
    use std::sync::Arc;

    use tower_lsp_server::gen_lsp_types::{
        Code, DidChangeWatchedFilesParams, FileChangeType, FileEvent, Position, Uri,
    };

    use super::*;

    const HOME: &str = "app/Home.php";
    const WEB: &str = "routes/web.php";
    const API: &str = "routes/api.php";
    const PANEL: &str = "Route::get('/panel', fn () => 1)->name('panel.show');";
    const LIST: &str = "Route::get('/list', fn () => 1)->name('api.list');";

    fn write_routes(root: &Path, path: &str, body: &str) {
        let source = format!(
            "<?php\nuse Illuminate\\Support\\Facades\\RateLimiter;\n\
             use Illuminate\\Support\\Facades\\Route;\n{body}\n"
        );
        write_file(&root.join(path), &source);
    }

    /// A Laravel project whose route files the index has read and let go of.
    fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, Backend) {
        let dir = tempfile::tempdir().unwrap();
        for (path, body) in files {
            write_routes(dir.path(), path, body);
        }
        let backend = sleeping_workspace(dir.path());
        backend.set_laravel_project(true);
        backend.ensure_workspace_indexed();
        for (path, _) in files {
            assert_asleep(&backend, &uri(dir.path(), path));
        }
        (dir, backend)
    }

    fn assert_asleep(backend: &Backend, uri: &str) {
        assert!(backend.dormant_files.read().contains(uri), "{uri}");
        assert!(backend.symbol_map_for(uri).is_none(), "{uri}");
    }

    fn open(backend: &Backend, root: &Path, path: &str, source: &str) -> String {
        let uri = uri(root, path);
        let buffer = Arc::new(source.to_string());
        backend.open_files.write().insert(uri.clone(), buffer);
        backend.update_ast(&uri, source);
        uri
    }

    fn watched(backend: &Backend, root: &Path, path: &str, kind: FileChangeType) {
        let uri = Uri::from_file_path(root.join(path)).unwrap();
        let changes = vec![FileEvent { uri, kind }];
        backend.apply_watched_file_changes(&DidChangeWatchedFilesParams { changes }, root);
    }

    /// The lines of the route names reported as unknown.
    fn unknown_routes(backend: &Backend, uri: &str, source: &str) -> Vec<u32> {
        let mut found = Vec::new();
        backend.collect_slow_diagnostics(uri, source, &mut found);
        let unknown = Some(Code::String("invalid_laravel_route".into()));
        found.retain(|diagnostic| diagnostic.code == unknown);
        found.iter().map(|it| it.range.start.line).collect()
    }

    #[test]
    fn a_route_of_a_sleeping_file_is_found_and_the_file_sleeps_on() {
        let (dir, backend) = project(&[(WEB, PANEL), (API, LIST)]);
        let web = std::fs::read_to_string(dir.path().join(WEB)).unwrap();
        open(&backend, dir.path(), WEB, &web);
        let source = "<?php\nroute('panel.show');\nroute('api.list');\nroute('no.such');\n";
        let home = open(&backend, dir.path(), HOME, source);

        assert_eq!(backend.cached_route_names()[..], ["api.list", "panel.show"]);

        assert_eq!(unknown_routes(&backend, &home, source), [3]);

        let api = uri(dir.path(), API);
        let declared = backend.resolve_definition(&home, source, Position::new(2, 8));
        assert_eq!(declared.len(), 1);
        assert_eq!(declared[0].uri.as_str(), api);
        assert_eq!(declared[0].range.start.line, 3);

        assert_asleep(&backend, &api);
    }

    #[test]
    fn a_route_declared_twice_has_the_order_of_its_files_whichever_is_open() {
        for path in [WEB, API] {
            let (dir, backend) = project(&[(WEB, PANEL), (API, PANEL)]);
            let routes = std::fs::read_to_string(dir.path().join(path)).unwrap();
            open(&backend, dir.path(), path, &routes);
            let source = "<?php\nroute('panel.show');\n";
            let home = open(&backend, dir.path(), HOME, source);
            let declared = backend.resolve_definition(&home, source, Position::new(1, 8));
            let files: Vec<_> = declared.iter().map(|place| place.uri.as_str()).collect();
            assert_eq!(
                files,
                [API, WEB].map(|path| uri(dir.path(), path)),
                "{path}"
            );
        }
    }

    #[test]
    fn a_rate_limiter_of_a_sleeping_route_file_is_found_and_the_file_sleeps_on() {
        let limit = "RateLimiter::for('uploads', fn () => null);";
        let (dir, backend) = project(&[(API, limit)]);
        assert_eq!(backend.cached_rate_limiters().names[..], ["uploads"]);
        let declared = backend.rate_limiter_location("uploads").unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        assert_eq!(declared.uri.as_str(), uri(&root, API));
        assert_asleep(&backend, &uri(dir.path(), API));
    }

    #[test]
    fn a_sleeping_route_file_changed_on_disk_gives_its_new_routes() {
        let (dir, backend) = project(&[(WEB, PANEL), (API, LIST)]);
        assert_eq!(backend.cached_route_names()[..], ["api.list", "panel.show"]);
        write_routes(
            dir.path(),
            API,
            "Route::get('/all', fn () => 1)->name('api.all');",
        );
        watched(&backend, dir.path(), API, FileChangeType::Changed);
        assert_eq!(backend.cached_route_names()[..], ["api.all", "panel.show"]);
        assert_asleep(&backend, &uri(dir.path(), API));
    }

    #[test]
    fn a_sleeping_route_file_that_another_one_loads_keeps_its_prefix() {
        let (dir, backend) = project(&[
            (API, "Route::name('v1.')->group(__DIR__ . '/v1/users.php');"),
            (
                "routes/v1/users.php",
                "Route::get('/users', fn () => 1)->name('users');",
            ),
        ]);
        assert_eq!(backend.cached_route_names()[..], ["v1.users"]);
        assert_asleep(&backend, &uri(dir.path(), "routes/v1/users.php"));
    }

    #[test]
    fn a_sleeping_route_file_the_settings_now_exclude_leaves_the_table() {
        let (dir, backend) = project(&[(WEB, PANEL), (API, LIST)]);
        assert_eq!(backend.cached_route_names()[..], ["api.list", "panel.show"]);
        let previous = backend.discovery_inputs();
        let excluded = "[indexing]\nsleep-workspace-files = true\nexclude = [\"routes/api.php\"]\n";
        backend.set_config(toml::from_str(excluded).unwrap());
        backend.reconcile_index_for_input_change(&previous);
        assert_eq!(backend.cached_route_names()[..], ["panel.show"]);
        assert!(!backend.dormant_files.read().contains(&uri(dir.path(), API)));
    }

    /// Whichever of the two finishes last, the file is held in one place.
    #[test]
    fn a_file_put_to_sleep_while_it_is_published_is_not_lost() {
        let (dir, backend) = project(&[(API, LIST)]);
        let api = uri(dir.path(), API);
        let source = std::fs::read_to_string(dir.path().join(API)).unwrap();
        let publishing = std::sync::atomic::AtomicBool::new(true);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while publishing.load(std::sync::atomic::Ordering::Acquire) {
                    backend.put_to_sleep([api.as_str()]);
                }
            });
            let kept = (0..2_000).all(|_| {
                backend.update_ast(&api, &source);
                backend.user_file_uris_unconfirmed(|_| true) == [api.as_str()]
            });
            publishing.store(false, std::sync::atomic::Ordering::Release);
            assert!(kept);
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_sleeping_route_file_that_cannot_be_read_loses_only_its_own_routes() {
        let (dir, backend) = project(&[
            (WEB, PANEL),
            (API, LIST),
            ("routes/gone.php", PANEL),
            ("routes/folder.php", PANEL),
            ("routes/device.php", PANEL),
        ]);
        let path = |name: &str| dir.path().join(name);
        for name in ["routes/gone.php", "routes/folder.php", "routes/device.php"] {
            std::fs::remove_file(path(name)).unwrap();
        }
        std::fs::create_dir(path("routes/folder.php")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", path("routes/device.php")).unwrap();
        std::fs::rename(path(API), path("shared.php")).unwrap();
        std::os::unix::fs::symlink(path("shared.php"), path(API)).unwrap();
        assert_eq!(backend.cached_route_names()[..], ["api.list", "panel.show"]);
    }

    /// Composer installs the package outside `vendor`, and its files sleep
    /// without the setting.
    #[test]
    fn a_route_of_a_package_installed_outside_vendor_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let path = "modules/shop/routes/web.php";
        write_routes(dir.path(), path, LIST);
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
        let package = crate::util::dir_uri_prefix(&dir.path().join("modules/shop"));
        let installed = &backend.workspace.installed_package_uri_prefixes;
        installed.lock().push(package);
        backend.ensure_workspace_indexed();
        assert_eq!(backend.cached_route_names()[..], ["api.list"]);
        assert_asleep(&backend, &uri(dir.path(), path));

        // The project registers no route of its own, so the package's do not
        // make its table complete.
        assert!(backend.cached_routes().routes[0].from_vendor);
        let source = "<?php\nroute('no.such');\n";
        let home = open(&backend, dir.path(), HOME, source);
        assert!(unknown_routes(&backend, &home, source).is_empty());

        write_routes(dir.path(), WEB, PANEL);
        watched(&backend, dir.path(), WEB, FileChangeType::Created);
        assert_eq!(unknown_routes(&backend, &home, source), [1]);
    }

    #[test]
    fn the_list_has_each_user_file_once() {
        let (dir, backend) = project(&[(WEB, PANEL), (API, LIST)]);
        let [web, api] = [WEB, API].map(|path| uri(dir.path(), path));
        backend.wake_dormant_files([web.as_str()]);
        backend.dormant_files.write().insert(web.clone());
        let vendor = crate::util::dir_uri_prefix(&dir.path().join("vendor"));
        let library = format!("{vendor}acme/kit/routes/web.php");
        backend.workspace.vendor_uri_prefixes.lock().push(vendor);
        let stub = "phpantom-stub://routes/web.php".to_string();
        backend.dormant_files.write().extend([library, stub]);
        backend.publish_parse_failure(&uri(dir.path(), HOME), Vec::new());
        assert_eq!(
            backend.user_file_uris_unconfirmed(|_| true),
            [api.as_str(), web.as_str()]
        );
        // A sleeping file whose latest parse failed has a state without a map.
        backend.publish_parse_failure(&api, Vec::new());
        assert_eq!(
            backend.user_file_uris_unconfirmed(|_| true),
            [api.as_str(), web.as_str()]
        );
        assert_eq!(backend.user_file_uris_unconfirmed(|uri| *uri == web), [web]);
    }

    #[test]
    fn a_file_that_falls_asleep_or_wakes_is_never_missing_from_the_list() {
        let (dir, backend) = project(&[(API, LIST)]);
        let api = uri(dir.path(), API);
        let moving = std::sync::atomic::AtomicBool::new(true);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..2_000 {
                    backend.wake_dormant_files([api.as_str()]);
                    backend.put_to_sleep([api.as_str()]);
                }
                moving.store(false, std::sync::atomic::Ordering::Release);
            });
            while moving.load(std::sync::atomic::Ordering::Acquire) {
                assert_eq!(backend.user_file_uris_unconfirmed(|_| true), [api.as_str()]);
            }
        });
    }
}
