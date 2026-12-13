//! Magento plugin and observer names: a declaration that replaces another
//! module's, or an earlier one of the same file, is reported, its name leads
//! to the declarations it is merged over, and Find References lists every
//! declaration of the name on its type or event.  A plugin on a class
//! Magento generates no interceptor for is reported too.

use crate::common::{hover_text_at, initialize_with_options, message_text, open_document};
use crate::navigation_helpers::{definitions_at, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/"
    } }
}"#;

const EVENTS_PATH: &str = "app/code/Acme/Shop/etc/events.xml";

const EVENTS: &str = r#"<?xml version="1.0"?>
<config>
    <event name="catalog_product_save_after">
        <observer name="inventory" instance="Acme\Shop\Observer\Sync"/>
        <observer name="indexer" instance="\Magento\CatalogInventory\Observer\Reindex" sortOrder="5"/>
        <observer name="cleaner" instance="Acme\Shop\Observer\Sync" disabled="true"/>
        <observer name="acme_one" instance="Acme\Shop\Observer\Sync"/>
        <observer name="acme_one" instance="Acme\Shop\Observer\Other"/>
    </event>
    <event name="catalog_product_delete_after">
        <observer name="inventory" instance="Acme\Shop\Observer\Sync"/>
    </event>
    <event name="customer_logout">
        <observer name="stock_reset" disabled="true"/>
    </event>
</config>
"#;

const FRONTEND_EVENTS_PATH: &str = "app/code/Acme/Shop/etc/frontend/events.xml";

const FRONTEND_EVENTS: &str = r#"<?xml version="1.0"?>
<config>
    <event name="catalog_product_save_after">
        <observer name="acme_one" instance="Acme\Shop\Observer\Storefront"/>
        <observer name="stock_alert" instance="Acme\Shop\Observer\Storefront"/>
    </event>
</config>
"#;

const DI_PATH: &str = "app/code/Acme/Shop/etc/di.xml";

const DI: &str = r#"<?xml version="1.0"?>
<config>
    <type name="Magento\Catalog\Model\Product">
        <plugin name="stock" type="Acme\Shop\Plugin\Stock"/>
        <plugin name="salable" sortOrder="20"/>
    </type>
    <type name="Magento\Catalog\Model\Category">
        <plugin name="stock" type="Acme\Shop\Plugin\Stock"/>
    </type>
    <type name="Acme\Shop\Model\Lazy">
        <plugin name="acme_lazy" type="Acme\Shop\Plugin\Stock"/>
    </type>
</config>
"#;

const INVENTORY_EVENTS_PATH: &str = "vendor/magento/module-catalog-inventory/etc/events.xml";

const INVENTORY_EVENTS: &str = r#"<?xml version="1.0"?>
<config>
    <event name="catalog_product_save_after">
        <observer name="inventory" instance="Magento\CatalogInventory\Observer\Save"/>
        <observer name="indexer" instance="Magento\CatalogInventory\Observer\Reindex"/>
        <observer name="cleaner" instance="Magento\CatalogInventory\Observer\Clean"/>
        <observer name="stock_alert" instance="Magento\CatalogInventory\Observer\Alert"/>
    </event>
</config>
"#;

const INVENTORY_FRONTEND_EVENTS_PATH: &str =
    "vendor/magento/module-catalog-inventory/etc/frontend/events.xml";

const INVENTORY_FRONTEND_EVENTS: &str = r#"<?xml version="1.0"?>
<config>
    <event name="customer_logout">
        <observer name="stock_reset" instance="Magento\CatalogInventory\Observer\Reset"/>
    </event>
</config>
"#;

const INVENTORY_DI_PATH: &str = "vendor/magento/module-catalog-inventory/etc/di.xml";

const INVENTORY_DI: &str = r#"<?xml version="1.0"?>
<config>
    <type name="Magento\Catalog\Model\Product">
        <plugin name="stock" type="Magento\CatalogInventory\Plugin\Stock"/>
        <plugin name="salable" type="Magento\CatalogInventory\Plugin\Salable"/>
    </type>
</config>
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/code/Acme/Shop/etc/module.xml",
        "<?xml version=\"1.0\"?>\n<config><module name=\"Acme_Shop\"/></config>\n",
    ),
    (EVENTS_PATH, EVENTS),
    (FRONTEND_EVENTS_PATH, FRONTEND_EVENTS),
    (DI_PATH, DI),
    (
        "app/code/Acme/Shop/Model/Lazy.php",
        "<?php\nnamespace Acme\\Shop\\Model;\nuse Magento\\Framework\\ObjectManager\\NoninterceptableInterface;\nclass Lazy implements NoninterceptableInterface {\n    public function load(): void {}\n}\n",
    ),
    (
        "app/code/Acme/Shop/Plugin/Stock.php",
        "<?php\nnamespace Acme\\Shop\\Plugin;\nclass Stock {\n    public function afterLoad($subject, $result) { return $result; }\n}\n",
    ),
    (
        "lib/Magento/Framework/ObjectManager/NoninterceptableInterface.php",
        "<?php\nnamespace Magento\\Framework\\ObjectManager;\ninterface NoninterceptableInterface {}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-catalog-inventory/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-catalog-inventory/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_CatalogInventory', __DIR__);\n",
    ),
    (INVENTORY_EVENTS_PATH, INVENTORY_EVENTS),
    (INVENTORY_FRONTEND_EVENTS_PATH, INVENTORY_FRONTEND_EVENTS),
    (INVENTORY_DI_PATH, INVENTORY_DI),
];

/// A store holding the module and a core module in `vendor/`, with `open`
/// open.
async fn store(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    for (path, source) in open {
        let language = if path.ends_with(".xml") { "xml" } else { "php" };
        open_document(&backend, &uri_for(&dir, path), language, source).await;
    }
    (backend, dir)
}

/// The file `location` is in, relative to the store, and its line.
fn relative(dir: &tempfile::TempDir, location: &Location) -> (String, u32) {
    let root = dunce::canonicalize(dir.path()).unwrap();
    let path = dunce::canonicalize(location.uri.to_file_path().unwrap()).unwrap();
    (
        path.strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/"),
        location.range.start.line,
    )
}

/// The line of the `nth` occurrence of `needle` in `content`, from 0.
fn line_of(content: &str, needle: &str, nth: usize) -> u32 {
    let (at, _) = content.match_indices(needle).nth(nth).unwrap();
    content[..at].matches('\n').count() as u32
}

/// The position inside the `nth` occurrence of `needle`.
fn position_of(content: &str, needle: &str, nth: usize) -> Position {
    let (at, _) = content.match_indices(needle).nth(nth).unwrap();
    let line = content[..at].matches('\n').count() as u32;
    let column = at - content[..at].rfind('\n').map_or(0, |newline| newline + 1);
    Position::new(line, column as u32 + 1)
}

fn diagnostics(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    code: &str,
) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(dir, path).as_str(), content, &mut out);
    out.iter()
        .filter(|d| matches!(&d.code, Some(Code::String(found)) if found == code))
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn an_observer_that_replaces_another_is_reported() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)]).await;

    // The same class (`\` and all) and a disabled declaration replace it
    // on purpose, and a name on another event is another observer.
    assert_eq!(
        diagnostics(&backend, &dir, EVENTS_PATH, EVENTS, "replaced_magento_observer"),
        vec![
            (
                line_of(EVENTS, "\"inventory\"", 0),
                "This replaces the observer 'inventory' Magento_CatalogInventory declares of the event 'catalog_product_save_after', so Magento\\CatalogInventory\\Observer\\Save never runs".to_string()
            ),
            (
                line_of(EVENTS, "\"acme_one\"", 1),
                "This file already declares the observer 'acme_one' of the event 'catalog_product_save_after', so this declaration replaces it and Acme\\Shop\\Observer\\Sync never runs".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn an_area_observer_that_replaces_a_global_one_is_reported() {
    // An area's class for an observer its own module declares globally is
    // the module's choice.
    let (backend, dir) = store(&[(FRONTEND_EVENTS_PATH, FRONTEND_EVENTS)]).await;

    assert_eq!(
        diagnostics(
            &backend,
            &dir,
            FRONTEND_EVENTS_PATH,
            FRONTEND_EVENTS,
            "replaced_magento_observer"
        ),
        vec![(
            line_of(FRONTEND_EVENTS, "\"stock_alert\"", 0),
            "This replaces the observer 'stock_alert' Magento_CatalogInventory declares of the event 'catalog_product_save_after' in the frontend area, so Magento\\CatalogInventory\\Observer\\Alert never runs".to_string()
        )]
    );
}

#[tokio::test]
async fn a_plugin_that_replaces_another_is_reported() {
    let (backend, dir) = store(&[(DI_PATH, DI)]).await;

    // A declaration with no class only changes the plugin, and a name on
    // another type is another plugin.
    assert_eq!(
        diagnostics(&backend, &dir, DI_PATH, DI, "replaced_magento_plugin"),
        vec![(
            line_of(DI, "\"stock\"", 0),
            "This replaces the plugin 'stock' Magento_CatalogInventory declares on Magento\\Catalog\\Model\\Product, so Magento\\CatalogInventory\\Plugin\\Stock never runs".to_string()
        )]
    );
}

#[tokio::test]
async fn a_plugin_on_a_noninterceptable_class_is_reported() {
    let (backend, dir) = store(&[(DI_PATH, DI)]).await;

    assert_eq!(
        diagnostics(&backend, &dir, DI_PATH, DI, "invalid_magento_plugin"),
        vec![(
            line_of(DI, "acme_lazy", 0),
            "Magento generates no interceptor for Acme\\Shop\\Model\\Lazy, which implements NoninterceptableInterface, so this plugin never runs".to_string()
        )]
    );
}

#[tokio::test]
async fn a_noninterceptable_class_has_no_intercepted_methods() {
    let lazy = FILES
        .iter()
        .find(|(path, _)| path.ends_with("Lazy.php"))
        .unwrap()
        .1;
    let (backend, dir) = store(&[("app/code/Acme/Shop/Model/Lazy.php", lazy)]).await;
    let uri = uri_for(&dir, "app/code/Acme/Shop/Model/Lazy.php");
    let lenses = backend
        .handle_code_lens(uri.as_str(), lazy)
        .unwrap_or_default();

    // The class's own lens still lists the plugin `di.xml` registers on
    // it, which the `di.xml` reports.
    let method_line = line_of(lazy, "function load", 0);
    assert!(
        lenses
            .iter()
            .filter(|lens| lens.range.start.line == method_line)
            .all(|lens| !lens
                .command
                .as_ref()
                .is_some_and(|command| command.title.contains("plugin"))),
        "{lenses:?}"
    );
}

#[tokio::test]
async fn a_replacing_observer_goes_to_the_one_it_replaces() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)]).await;
    let found = definitions_at(
        &backend,
        &uri_for(&dir, EVENTS_PATH),
        position_of(EVENTS, "\"inventory\"", 0),
    )
    .await;

    assert_eq!(
        found
            .iter()
            .map(|location| relative(&dir, location))
            .collect::<Vec<_>>(),
        vec![(
            INVENTORY_EVENTS_PATH.to_string(),
            line_of(INVENTORY_EVENTS, "\"inventory\"", 0)
        )]
    );
}

#[tokio::test]
async fn a_disabling_or_changing_declaration_goes_to_the_one_it_changes() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS), (DI_PATH, DI)]).await;
    let disabling = definitions_at(
        &backend,
        &uri_for(&dir, EVENTS_PATH),
        position_of(EVENTS, "\"cleaner\"", 0),
    )
    .await;
    let changing = definitions_at(
        &backend,
        &uri_for(&dir, DI_PATH),
        position_of(DI, "\"salable\"", 0),
    )
    .await;

    assert_eq!(
        disabling
            .iter()
            .chain(&changing)
            .map(|location| relative(&dir, location))
            .collect::<Vec<_>>(),
        vec![
            (
                INVENTORY_EVENTS_PATH.to_string(),
                line_of(INVENTORY_EVENTS, "\"cleaner\"", 0)
            ),
            (
                INVENTORY_DI_PATH.to_string(),
                line_of(INVENTORY_DI, "\"salable\"", 0)
            ),
        ]
    );
}

#[tokio::test]
async fn an_area_declaration_goes_to_every_global_one_it_is_merged_over() {
    let (backend, dir) = store(&[(FRONTEND_EVENTS_PATH, FRONTEND_EVENTS)]).await;
    let found = definitions_at(
        &backend,
        &uri_for(&dir, FRONTEND_EVENTS_PATH),
        position_of(FRONTEND_EVENTS, "\"acme_one\"", 0),
    )
    .await;

    assert_eq!(
        found
            .iter()
            .map(|location| relative(&dir, location))
            .collect::<Vec<_>>(),
        vec![
            (EVENTS_PATH.to_string(), line_of(EVENTS, "\"acme_one\"", 0)),
            (EVENTS_PATH.to_string(), line_of(EVENTS, "\"acme_one\"", 1)),
        ]
    );
}

#[tokio::test]
async fn the_first_declaration_of_a_name_goes_to_itself() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)]).await;
    let found = definitions_at(
        &backend,
        &uri_for(&dir, EVENTS_PATH),
        position_of(EVENTS, "\"acme_one\"", 0),
    )
    .await;

    assert_eq!(
        found
            .iter()
            .map(|location| relative(&dir, location))
            .collect::<Vec<_>>(),
        vec![(EVENTS_PATH.to_string(), line_of(EVENTS, "\"acme_one\"", 0))]
    );
}

#[tokio::test]
async fn references_list_every_declaration_of_the_name_on_its_event() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, EVENTS_PATH),
        position_of(EVENTS, "\"inventory\"", 0),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| {
            relative(
                &dir,
                &Location {
                    uri: uri.clone(),
                    range: Range::new(Position::new(*line, 0), Position::new(*line, 0)),
                },
            )
        })
        .collect();
    found.sort();

    // The observer of the same name on another event is not one of them.
    assert_eq!(
        found,
        vec![
            (EVENTS_PATH.to_string(), line_of(EVENTS, "\"inventory\"", 0)),
            (
                INVENTORY_EVENTS_PATH.to_string(),
                line_of(INVENTORY_EVENTS, "\"inventory\"", 0)
            ),
        ]
    );
}

#[tokio::test]
async fn references_list_every_declaration_of_the_name_on_its_type() {
    let (backend, dir) = store(&[(DI_PATH, DI)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, DI_PATH),
        position_of(DI, "\"stock\"", 0),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| {
            relative(
                &dir,
                &Location {
                    uri: uri.clone(),
                    range: Range::new(Position::new(*line, 0), Position::new(*line, 0)),
                },
            )
        })
        .collect();
    found.sort();

    assert_eq!(
        found,
        vec![
            (DI_PATH.to_string(), line_of(DI, "\"stock\"", 0)),
            (
                INVENTORY_DI_PATH.to_string(),
                line_of(INVENTORY_DI, "\"stock\"", 0)
            ),
        ]
    );
}

#[tokio::test]
async fn hover_on_a_plugin_name_lists_its_declarations() {
    let (backend, dir) = store(&[(DI_PATH, DI)]).await;
    let position = position_of(DI, "\"salable\"", 0);
    let hover = hover_text_at(
        &backend,
        &uri_for(&dir, DI_PATH),
        position.line,
        position.character,
    )
    .await
    .unwrap();

    assert!(
        hover.contains("On `\\Magento\\Catalog\\Model\\Product`"),
        "{hover}"
    );
    assert!(
        hover
            .contains("- Magento_CatalogInventory: `\\Magento\\CatalogInventory\\Plugin\\Salable`"),
        "{hover}"
    );
    assert!(hover.contains("- Acme_Shop: changes it"), "{hover}");
}

#[tokio::test]
async fn a_global_disable_goes_to_the_area_declarations_it_disables() {
    let (backend, dir) = store(&[(EVENTS_PATH, EVENTS)]).await;
    let found = definitions_at(
        &backend,
        &uri_for(&dir, EVENTS_PATH),
        position_of(EVENTS, "\"stock_reset\"", 0),
    )
    .await;

    // Each area's configuration is merged over the global one, so the
    // storefront's observer is turned off, though it loads later.
    assert_eq!(
        found
            .iter()
            .map(|location| relative(&dir, location))
            .collect::<Vec<_>>(),
        vec![(
            INVENTORY_FRONTEND_EVENTS_PATH.to_string(),
            line_of(INVENTORY_FRONTEND_EVENTS, "\"stock_reset\"", 0)
        )]
    );
}
