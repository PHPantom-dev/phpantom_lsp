//! Magento extension attributes: the accessors every module's
//! `extension_attributes.xml` adds to a data interface's generated
//! extension interface and class, their types, completion, navigation to
//! the declaring XML, Find References, and the getters nothing declares.

use crate::common::{
    completion_response, initialize_with_options, message_text, open_document, prepare_rename,
    response_labels,
};
use crate::navigation_helpers::{definitions_at, position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/",
        "Magento\\Catalog\\": "vendor/magento/module-catalog/"
    } }
}"#;

const ATTRIBUTES_PATH: &str = "app/code/Acme/Shop/etc/extension_attributes.xml";

const ATTRIBUTES: &str = r#"<?xml version="1.0"?>
<config>
    <extension_attributes for="Magento\Catalog\Api\Data\ProductInterface">
        <attribute code="gift_note" type="string"/>
        <attribute code="stock_item" type="Acme\Shop\Api\Data\StockItemInterface"/>
    </extension_attributes>
</config>
"#;

const CATALOG_ATTRIBUTES_PATH: &str = "vendor/magento/module-catalog/etc/extension_attributes.xml";

const CATALOG_ATTRIBUTES: &str = r#"<?xml version="1.0"?>
<config>
    <extension_attributes for="Magento\Catalog\Api\Data\ProductInterface">
        <attribute code="website_ids" type="int[]"/>
        <attribute code="stock_item" type="string"/>
    </extension_attributes>
</config>
"#;

const CHECKOUT_PATH: &str = "app/code/Acme/Shop/Model/Checkout.php";

const CHECKOUT: &str = r#"<?php
declare(strict_types=1);

namespace Acme\Shop\Model;

use Acme\Shop\Api\Data\StockItemInterface;
use Magento\Catalog\Api\Data\ProductInterface;

final class Checkout
{
    public function run(ProductInterface $product, StockItemInterface $stock): void
    {
        $extension = $product->getExtensionAttributes();
        $item = $extension->getStockItem();
        $this->label($item);
        $extension->setStockItem($stock)->setGiftNote('Thanks');
        $this->label($extension->getWebsiteIds());
        $extension->getNothing();
    }

    public function label(string $label): void {}
}
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (
        "app/code/Acme/Shop/etc/module.xml",
        "<?xml version=\"1.0\"?>\n<config><module name=\"Acme_Shop\"><sequence><module name=\"Magento_Catalog\"/></sequence></module></config>\n",
    ),
    (ATTRIBUTES_PATH, ATTRIBUTES),
    (CHECKOUT_PATH, CHECKOUT),
    (
        "app/code/Acme/Shop/Api/Data/StockItemInterface.php",
        "<?php\nnamespace Acme\\Shop\\Api\\Data;\ninterface StockItemInterface {\n    public function getQty(): float;\n}\n",
    ),
    (
        "lib/Magento/Framework/Api/ExtensionAttributesInterface.php",
        "<?php\nnamespace Magento\\Framework\\Api;\ninterface ExtensionAttributesInterface {}\n",
    ),
    (
        "lib/Magento/Framework/Api/AbstractSimpleObject.php",
        "<?php\nnamespace Magento\\Framework\\Api;\nabstract class AbstractSimpleObject {\n    public function __toArray() { return []; }\n}\n",
    ),
    (
        "vendor/magento/module-catalog/Api/Data/ProductInterface.php",
        "<?php\nnamespace Magento\\Catalog\\Api\\Data;\ninterface ProductInterface {\n    /** @return \\Magento\\Catalog\\Api\\Data\\ProductExtensionInterface */\n    public function getExtensionAttributes();\n}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-catalog/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-catalog/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Catalog', __DIR__);\n",
    ),
    (
        "vendor/magento/module-catalog/etc/module.xml",
        "<?xml version=\"1.0\"?>\n<config><module name=\"Magento_Catalog\"/></config>\n",
    ),
    (CATALOG_ATTRIBUTES_PATH, CATALOG_ATTRIBUTES),
];

/// A store holding the module and the catalog module in `vendor/`, with
/// `open` open.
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

/// The messages of every diagnostic in `content`, sorted.
fn diagnostics(backend: &Backend, uri: &Uri, content: &str) -> Vec<String> {
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut out);
    let mut messages: Vec<String> = out
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    messages.sort();
    messages
}

/// The file `location` is in, relative to the store, with `/` separators.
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

#[tokio::test]
async fn accessors_are_typed_by_the_merged_declarations() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT)]).await;
    let uri = uri_for(&dir, CHECKOUT_PATH);

    // The project's module loads after the catalog, so its type for
    // `stock_item` wins; the setter returns the extension for the chain.
    assert_eq!(
        diagnostics(&backend, &uri, CHECKOUT),
        vec![
            "Argument 1 ($label) expects string, got Acme\\Shop\\Api\\Data\\StockItemInterface|null"
                .to_string(),
            "Argument 1 ($label) expects string, got array<int>|null".to_string(),
            "Method Magento\\Catalog\\Api\\Data\\ProductExtensionInterface::getNothing() not found"
                .to_string(),
        ]
    );
}

#[tokio::test]
async fn the_extension_completes_the_accessors() {
    let content = CHECKOUT.replace(
        "        $extension->getNothing();",
        "        $extension->\n        ;",
    );
    let (backend, dir) = store(&[(CHECKOUT_PATH, &content)]).await;
    let uri = uri_for(&dir, CHECKOUT_PATH);
    let at = position_in(&content, "$extension->\n", "$extension->".len());

    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);

    for accessor in [
        "getGiftNote",
        "setGiftNote",
        "getStockItem",
        "setStockItem",
        "getWebsiteIds",
        "setWebsiteIds",
    ] {
        assert!(
            labels.iter().any(|label| label.starts_with(accessor)),
            "expected {accessor} among {labels:?}"
        );
    }
}

#[tokio::test]
async fn an_accessor_goes_to_every_module_that_declares_the_attribute() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT)]).await;
    let found = definitions_at(
        &backend,
        &uri_for(&dir, CHECKOUT_PATH),
        position_in(CHECKOUT, "getStockItem", 3),
    )
    .await;
    let found: Vec<(String, u32)> = found
        .iter()
        .map(|location| (relative(&dir, &location.uri), location.range.start.line))
        .collect();

    assert_eq!(
        found,
        vec![
            (
                CATALOG_ATTRIBUTES_PATH.to_string(),
                line_of(CATALOG_ATTRIBUTES, "stock_item")
            ),
            (
                ATTRIBUTES_PATH.to_string(),
                line_of(ATTRIBUTES, "stock_item")
            ),
        ]
    );
}

/// Every reference the store finds from `position` in `path`, sorted.
async fn references(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    position: Position,
) -> Vec<(String, u32)> {
    let mut found: Vec<(String, u32)> = references_at(backend, &uri_for(dir, path), position)
        .await
        .iter()
        .map(|(uri, line)| (relative(dir, uri), *line))
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn references_list_the_declarations_and_both_accessors() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT)]).await;
    let expected = {
        let mut expected = vec![
            (
                ATTRIBUTES_PATH.to_string(),
                line_of(ATTRIBUTES, "stock_item"),
            ),
            (
                CATALOG_ATTRIBUTES_PATH.to_string(),
                line_of(CATALOG_ATTRIBUTES, "stock_item"),
            ),
            (CHECKOUT_PATH.to_string(), line_of(CHECKOUT, "getStockItem")),
            (CHECKOUT_PATH.to_string(), line_of(CHECKOUT, "setStockItem")),
        ];
        expected.sort();
        expected
    };

    let from_the_getter = references(
        &backend,
        &dir,
        CHECKOUT_PATH,
        position_in(CHECKOUT, "getStockItem", 3),
    )
    .await;
    assert_eq!(from_the_getter, expected);

    let from_the_code = references(
        &backend,
        &dir,
        ATTRIBUTES_PATH,
        position_in(ATTRIBUTES, "stock_item", 3),
    )
    .await;
    assert_eq!(from_the_code, expected);
}

#[tokio::test]
async fn an_accessor_cannot_be_renamed() {
    // Only the project's module declares `gift_note`, so nothing about
    // its declaration is in `vendor/`.
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT)]).await;
    let at = position_in(CHECKOUT, "setGiftNote", 3);

    assert!(
        prepare_rename(
            &backend,
            &uri_for(&dir, CHECKOUT_PATH),
            at.line,
            at.character
        )
        .await
        .is_none()
    );
}

#[tokio::test]
async fn an_edited_declaration_changes_the_accessors() {
    let (backend, dir) = store(&[(CHECKOUT_PATH, CHECKOUT)]).await;
    let uri = uri_for(&dir, CHECKOUT_PATH);
    assert!(
        !diagnostics(&backend, &uri, CHECKOUT)
            .iter()
            .any(|message| message.contains("getGiftNote") || message.contains("setGiftNote"))
    );

    let edited = ATTRIBUTES.replace("gift_note", "gift_message");
    open_document(&backend, &uri_for(&dir, ATTRIBUTES_PATH), "xml", &edited).await;

    assert!(
        diagnostics(&backend, &uri, CHECKOUT).contains(
            &"Method Magento\\Catalog\\Api\\Data\\ProductExtensionInterface::setGiftNote() not found"
                .to_string()
        )
    );
}
