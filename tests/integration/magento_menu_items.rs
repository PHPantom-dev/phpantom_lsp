//! Magento admin menu items: navigation to the `<add>` that declares an
//! item, Find References, completion, and hover in the `menu.xml` files
//! that name them.

use crate::common::{
    completion_response, hover_text_at, initialize_with_options, open_document, response_labels,
};
use crate::navigation_helpers::{definitions_at, position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const MENU_PATH: &str = "app/code/Acme/Shop/etc/adminhtml/menu.xml";

const MENU: &str = r#"<?xml version="1.0"?>
<config>
    <menu>
        <add id="Acme_Shop::carts" title="Carts" module="Acme_Shop" parent="Magento_Sales::sales" resource="Magento_Sales::sales"/>
        <add id="Acme_Shop::carts_lost" title="Lost Carts" module="Acme_Shop" parent="Acme_Shop::carts" resource="Acme_Shop::carts"/>
        <update id="Magento_Sales::sales_order" title="All Orders"/>
        <remove id="Magento_Sales::sales_invoice"/>
    </menu>
</config>
"#;

const CORE_MENU_PATH: &str = "vendor/magento/module-sales/etc/adminhtml/menu.xml";

const CORE_MENU: &str = r#"<?xml version="1.0"?>
<config>
    <menu>
        <add id="Magento_Sales::sales" title="Sales" module="Magento_Sales" sortOrder="15" resource="Magento_Sales::sales"/>
        <add id="Magento_Sales::sales_order" title="Orders" module="Magento_Sales" parent="Magento_Sales::sales" resource="Magento_Sales::sales_order"/>
        <add id="Magento_Sales::sales_invoice" title="Invoices" module="Magento_Sales" parent="Magento_Sales::sales" resource="Magento_Sales::sales_invoice"/>
    </menu>
</config>
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (MENU_PATH, MENU),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-sales/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-sales/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\n\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Sales', __DIR__);\n",
    ),
    (CORE_MENU_PATH, CORE_MENU),
];

/// A store holding the module and a core module in `vendor/`, with the
/// module's `menu.xml` open as `menu`.
async fn store(menu: &str) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    open_document(&backend, &uri_for(&dir, MENU_PATH), "xml", menu).await;
    (backend, dir)
}

/// The file `uri` is, relative to the store, with `/` separators.
fn relative(dir: &tempfile::TempDir, uri: &Uri) -> String {
    let root = dunce::canonicalize(dir.path()).unwrap();
    let path = dunce::canonicalize(uri.to_file_path().unwrap()).unwrap();
    path.strip_prefix(&root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

fn line_of(content: &str, needle: &str) -> u32 {
    position_in(content, needle, 0).line
}

/// The position just inside the item name after the `::` in `needle`.
fn after_module(content: &str, needle: &str) -> Position {
    position_in(content, needle, needle.find("::").unwrap() + 3)
}

async fn definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    at: Position,
) -> Vec<(String, u32)> {
    definitions_at(backend, &uri_for(dir, MENU_PATH), at)
        .await
        .iter()
        .map(|location| (relative(dir, &location.uri), location.range.start.line))
        .collect()
}

#[tokio::test]
async fn an_item_goes_to_the_add_that_declares_it() {
    let (backend, dir) = store(MENU).await;
    let core = |needle: &str| vec![(CORE_MENU_PATH.to_string(), line_of(CORE_MENU, needle))];

    let at = after_module(MENU, "parent=\"Magento_Sales::sales\"");
    assert_eq!(
        definitions(&backend, &dir, at).await,
        core("id=\"Magento_Sales::sales\"")
    );
    let at = after_module(MENU, "<update id=\"Magento_Sales::sales_order\"");
    assert_eq!(
        definitions(&backend, &dir, at).await,
        core("Magento_Sales::sales_order\" title")
    );
    let at = after_module(MENU, "<remove id=\"Magento_Sales::sales_invoice\"");
    assert_eq!(
        definitions(&backend, &dir, at).await,
        core("Magento_Sales::sales_invoice\" title")
    );
    let at = after_module(MENU, "parent=\"Acme_Shop::carts\"");
    assert_eq!(
        definitions(&backend, &dir, at).await,
        vec![(
            MENU_PATH.to_string(),
            line_of(MENU, "id=\"Acme_Shop::carts\"")
        )]
    );

    // A `resource` is an ACL resource, which no `acl.xml` here declares,
    // not the item of the same name.
    let at = after_module(MENU, "resource=\"Magento_Sales::sales\"");
    assert!(definitions(&backend, &dir, at).await.is_empty());
}

#[tokio::test]
async fn references_list_every_place_that_names_the_item() {
    let (backend, dir) = store(MENU).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, MENU_PATH),
        after_module(MENU, "parent=\"Magento_Sales::sales\""),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();
    found.dedup();
    let mut expected = vec![
        (
            MENU_PATH.to_string(),
            line_of(MENU, "id=\"Acme_Shop::carts\""),
        ),
        (
            CORE_MENU_PATH.to_string(),
            line_of(CORE_MENU, "id=\"Magento_Sales::sales\""),
        ),
    ];
    expected.sort();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn items_complete_where_one_is_read() {
    let all = vec![
        "Acme_Shop::carts",
        "Acme_Shop::carts_lost",
        "Magento_Sales::sales",
        "Magento_Sales::sales_invoice",
        "Magento_Sales::sales_order",
    ];
    for (written, typed) in [
        ("parent=\"Acme_Shop::carts\"", "parent=\"\""),
        (
            "<update id=\"Magento_Sales::sales_order\"",
            "<update id=\"\"",
        ),
        (
            "<remove id=\"Magento_Sales::sales_invoice\"",
            "<remove id=\"\"",
        ),
    ] {
        let source = MENU.replace(written, typed);
        let (backend, dir) = store(&source).await;
        let at = position_in(&source, typed, typed.len() - 1);
        let uri = uri_for(&dir, MENU_PATH);
        let labels =
            response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
        assert_eq!(labels, all, "{typed}");
    }

    // A new item's own id is not completed from the items already there.
    let typed = "<add id=\"Mag\"";
    let source = MENU.replace("<add id=\"Acme_Shop::carts_lost\"", typed);
    let (backend, dir) = store(&source).await;
    let at = position_in(&source, typed, typed.len() - 1);
    let uri = uri_for(&dir, MENU_PATH);
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert!(
        !labels.contains(&"Magento_Sales::sales".to_string()),
        "{labels:?}"
    );
}

#[tokio::test]
async fn hover_shows_the_title_and_the_path_through_the_parents() {
    let (backend, dir) = store(MENU).await;
    let uri = uri_for(&dir, MENU_PATH);
    let hover_at = async |needle: &str| {
        let at = after_module(MENU, needle);
        hover_text_at(&backend, &uri, at.line, at.character)
            .await
            .unwrap()
    };
    let hover = hover_at("parent=\"Acme_Shop::carts\"").await;
    assert!(hover.contains("Title: Sales › Carts"), "{hover}");
    let hover = hover_at("id=\"Acme_Shop::carts_lost\"").await;
    assert!(
        hover.contains("Title: Sales › Carts › Lost Carts"),
        "{hover}"
    );
    // An `<update>` that retitles an item overrides its `<add>`.
    let hover = hover_at("<update id=\"Magento_Sales::sales_order\"").await;
    assert!(hover.contains("Title: Sales › All Orders"), "{hover}");
}
