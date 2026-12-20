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
