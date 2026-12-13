//! Magento UI component names: a layout's `<uiComponent name>` leads to the
//! component's files, completes, shows them on hover, is reported when no
//! module has one, and Find References on a component's file lists the
//! layouts that place it.

use crate::common::{
    completion_response, hover_text_at, initialize_with_options, message_text, open_document,
    response_labels,
};
use crate::navigation_helpers::{definitions_at, position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": { "Acme\\Shop\\": "app/code/Acme/Shop/" } }
}"#;

const LAYOUT_PATH: &str = "app/code/Acme/Shop/view/adminhtml/layout/acme_cart_index.xml";

const LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceContainer name="content">
            <uiComponent name="acme_cart_listing"/>
            <uiComponent name="customer_listing"/>
            <uiComponent name="acme_nowhere"/>
        </referenceContainer>
    </body>
</page>
"#;

const FRONTEND_LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_view.xml";

const FRONTEND_LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceContainer name="content">
            <uiComponent name="acme_cart_listing"/>
        </referenceContainer>
    </body>
</page>
"#;

const LISTING_PATH: &str = "app/code/Acme/Shop/view/adminhtml/ui_component/acme_cart_listing.xml";
const BASE_LISTING_PATH: &str = "app/code/Acme/Shop/view/base/ui_component/acme_cart_listing.xml";
const FRONTEND_LISTING_PATH: &str =
    "app/code/Acme/Shop/view/frontend/ui_component/acme_cart_listing.xml";

const LISTING: &str = r#"<?xml version="1.0"?>
<listing>
    <settings>
        <spinner>acme_cart_columns</spinner>
    </settings>
</listing>
"#;

const CORE_LISTING_PATH: &str =
    "vendor/magento/module-customer/view/adminhtml/ui_component/customer_listing.xml";

const CORE_LAYOUT_PATH: &str =
    "vendor/magento/module-customer/view/adminhtml/layout/customer_index_index.xml";

const CORE_LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceContainer name="content">
            <uiComponent name="customer_listing"/>
        </referenceContainer>
    </body>
</page>
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (LAYOUT_PATH, LAYOUT),
    (FRONTEND_LAYOUT_PATH, FRONTEND_LAYOUT),
    (LISTING_PATH, LISTING),
    (BASE_LISTING_PATH, LISTING),
    (FRONTEND_LISTING_PATH, LISTING),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-customer/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-customer/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\n\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Customer', __DIR__);\n",
    ),
    (CORE_LISTING_PATH, LISTING),
    (CORE_LAYOUT_PATH, CORE_LAYOUT),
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
        open_document(&backend, &uri_for(&dir, path), "xml", source).await;
    }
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

/// The position just inside the quoted name `name` in `content`.
fn in_name(content: &str, name: &str) -> Position {
    position_in(content, &format!("\"{name}\""), 2)
}

/// The files of what go-to-definition finds at `at` in the file at `path`.
async fn definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    at: Position,
) -> Vec<String> {
    let mut found: Vec<String> = definitions_at(backend, &uri_for(dir, path), at)
        .await
        .iter()
        .map(|location| relative(dir, &location.uri))
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn a_component_name_goes_to_its_files_of_the_layouts_area() {
    let (backend, dir) = store(&[
        (LAYOUT_PATH, LAYOUT),
        (FRONTEND_LAYOUT_PATH, FRONTEND_LAYOUT),
    ])
    .await;
    assert_eq!(
        definitions(
            &backend,
            &dir,
            LAYOUT_PATH,
            in_name(LAYOUT, "acme_cart_listing")
        )
        .await,
        vec![LISTING_PATH.to_string(), BASE_LISTING_PATH.to_string()]
    );
    assert_eq!(
        definitions(
            &backend,
            &dir,
            FRONTEND_LAYOUT_PATH,
            in_name(FRONTEND_LAYOUT, "acme_cart_listing")
        )
        .await,
        vec![
            BASE_LISTING_PATH.to_string(),
            FRONTEND_LISTING_PATH.to_string()
        ]
    );
    // A core module's component, in `vendor/`.
    assert_eq!(
        definitions(
            &backend,
            &dir,
            LAYOUT_PATH,
            in_name(LAYOUT, "customer_listing")
        )
        .await,
        vec![CORE_LISTING_PATH.to_string()]
    );
}

#[tokio::test]
async fn references_on_a_components_file_list_the_layouts_that_place_it() {
    let (backend, dir) = store(&[(LISTING_PATH, LISTING)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, LISTING_PATH),
        position_in(LISTING, "<listing>", 3),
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
            LAYOUT_PATH.to_string(),
            in_name(LAYOUT, "acme_cart_listing").line,
        ),
        (
            FRONTEND_LAYOUT_PATH.to_string(),
            in_name(FRONTEND_LAYOUT, "acme_cart_listing").line,
        ),
        (LISTING_PATH.to_string(), 0),
        (BASE_LISTING_PATH.to_string(), 0),
        (FRONTEND_LISTING_PATH.to_string(), 0),
    ];
    expected.sort();
    assert_eq!(found, expected);

    // A core component is placed by a layout in `vendor/`.
    let found = references_at(
        &backend,
        &uri_for(&dir, LAYOUT_PATH),
        in_name(LAYOUT, "customer_listing"),
    )
    .await;
    let mut found: Vec<String> = found.iter().map(|(uri, _)| relative(&dir, uri)).collect();
    found.sort();
    found.dedup();
    assert_eq!(
        found,
        vec![
            LAYOUT_PATH.to_string(),
            CORE_LAYOUT_PATH.to_string(),
            CORE_LISTING_PATH.to_string(),
        ]
    );
}

#[tokio::test]
async fn component_names_complete_in_a_layout() {
    let (backend, dir) = store(&[]).await;
    let source = LAYOUT.replace("\"acme_nowhere\"", "\"\"");
    let uri = uri_for(&dir, LAYOUT_PATH);
    open_document(&backend, &uri, "xml", &source).await;
    let at = position_in(&source, "name=\"\"", "name=\"".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, vec!["acme_cart_listing", "customer_listing"]);
}

#[tokio::test]
async fn hover_lists_the_files_of_a_component() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    let at = in_name(LAYOUT, "customer_listing");
    let hover = hover_text_at(&backend, &uri_for(&dir, LAYOUT_PATH), at.line, at.character)
        .await
        .unwrap();
    assert!(hover.contains("UI component"), "{hover}");
    assert!(hover.contains("customer_listing.xml"), "{hover}");
}

#[tokio::test]
async fn a_component_no_module_has_a_file_for_is_reported() {
    let (backend, dir) = store(&[(LAYOUT_PATH, LAYOUT)]).await;
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri_for(&dir, LAYOUT_PATH).as_str(), LAYOUT, &mut out);
    let found: Vec<(u32, String)> = out
        .iter()
        .filter(
            |d| matches!(&d.code, Some(Code::String(code)) if code == "invalid_magento_ui_component"),
        )
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect();
    assert_eq!(
        found,
        vec![(
            in_name(LAYOUT, "acme_nowhere").line,
            "Unknown UI component 'acme_nowhere'".to_string()
        )]
    );
}
